//! `poke` (docs/v2-design.md §3.3, docs/v3-intents.md §3.5). Anyone may ask the vault to
//! check a user's health. The vault refuses for free whatever can't end in a rescue, picks
//! the asset a rescue would spend, builds the program's input from chain state alone, and
//! asks OutLayer to run the pinned program. A "rescue" answer must also cover the target.

use crate::program::{PokeSetup, SecretsRef};
use crate::{emit, quote, Vault, VaultExt, SEC_NS};
use near_sdk::json_types::U128;
use near_sdk::serde_json::{json, Value};
use near_sdk::{env, near, AccountId, Gas, GasWeight, NearToken, Promise, PromiseOrValue};
use crate::RescueRequest;

/// The smallest rescue 1Click will quote on this route: 2 USDC.
pub const MIN_RESCUE: u128 = 2_000_000;
/// One poke per user at a time, and at most one every 30 s.
pub const POKE_MIN_INTERVAL_NS: u64 = 30 * SEC_NS;
/// A pending poke older than this counts as gone: OutLayer's own staleness (design §3.3).
pub const POKE_STALE_BLOCKS: u64 = 400;
/// `request_execution` needs at least 100 Tgas, and OutLayer asks callers to attach 300.
pub const MIN_POKE_GAS: Gas = Gas::from_tgas(300);
/// A poke may attach at most this many times `poke_min_deposit`. When OutLayer's settlement
/// fails after it took the request, the callback sees the same `Failed` as a refusal at the
/// door and refunds what it forwarded: the cap bounds what that can ever cost the vault.
pub const MAX_DEPOSIT_FACTOR: u128 = 4;
/// The callback runs the v1 rescue, which needs at least 60 Tgas (B6 kept 80).
/// v3: 40 more than v2-beta's 80, since the callback now also attaches the verifier's
/// `mt_transfer` (20) and its own callback (15), and may read up to 200 rescue records.
pub const GAS_ON_HEALTH_RESULT: Gas = Gas::from_tgas(120);
/// Held by the vault from each poke for the pending record's storage, and refunded when the
/// poke settles. Inside NEAR Intents a deposit address needs no token storage.
pub const POKE_HELD: NearToken = NearToken::from_millinear(3);
/// What a poke rescue keeps of the held part: the rescue record's and the paid deposit address's storage.
pub const RESCUE_STORAGE: NearToken = NearToken::from_millinear(2);
/// A rescue whose value is within this of what it was allowed counts as as large as it may be.
pub const FULL_SIZE_SLACK: u128 = 1_000_000;

/// A user's poke state, under its own key so the v1 state layout is untouched.
#[near(serializers = [borsh])]
#[derive(Clone, Debug, PartialEq, Default)]
pub struct PokeState {
    pub pending: Option<Pending>,
    /// A pending poke that went stale and was replaced: its callback can still arrive and
    /// settle it, so its poker's money is never stranded.
    pub stale: Option<Pending>,
    pub last_at_ns: u64,
    pub next_nonce: u64,
}

#[near(serializers = [borsh])]
#[derive(Clone, Debug, PartialEq)]
pub struct Pending {
    pub caller: AccountId,
    pub nonce: u64,
    pub at_block: u64,
    pub held: u128,
    /// What went on to OutLayer. If OutLayer refuses the request, NEAR returns it to the
    /// vault, and the callback sends it back to the poker.
    pub forwarded: u128,
    /// The assets this poke offered the program, in the user's order; a rescue answer must
    /// name one of them (the program passes over dust, R-I7).
    pub assets: Vec<String>,
}

/// `poke2:` since I7 changed `Pending` (one asset became a list): a record in I4's layout under
/// `poke:` is never read as the new one.
fn state_key(user: &AccountId) -> Vec<u8> {
    [b"poke2:".as_slice(), user.as_bytes()].concat()
}

pub(crate) fn load_state(user: &AccountId) -> PokeState {
    env::storage_read(&state_key(user))
        .map(|bytes| near_sdk::borsh::from_slice(&bytes).unwrap_or_else(|_| env::panic_str("a poke record can't be read")))
        .unwrap_or_default()
}

pub(crate) fn save_state(user: &AccountId, state: &PokeState) {
    let bytes = near_sdk::borsh::to_vec(state).unwrap_or_else(|_| env::panic_str("a poke record can't be written"));
    env::storage_write(&state_key(user), &bytes);
}

/// What the program reads on stdin (docs/v2-status.md, "Input", and docs/v3-intents.md §4).
/// Every field comes from the vault: the poker chooses nothing but which mirror to fetch the
/// program from. The first asset's fields sit at the top level, as v2-beta's, and any further
/// assets in `fallbacks`, in the user's order; the program spends the first that isn't dust.
pub struct ProgramInput<'a> {
    pub user: &'a AccountId,
    pub hl_address: &'a str,
    pub hl_api: &'a str,
    pub trigger: f64,
    pub target: f64,
    /// Never empty.
    pub assets: &'a [PokeAsset],
}

/// One asset a poke offers the program. For the USD asset `max_amount` already holds the
/// caps; for any other asset it is the reserve in that asset's units and `max_usd` holds them.
#[derive(Clone, Debug, PartialEq)]
pub struct PokeAsset {
    pub asset: String,
    pub max_amount: u128,
    /// `Some(min(per rescue, left today))` when the asset isn't the USD asset.
    pub max_usd: Option<u128>,
}

impl PokeAsset {
    fn fields(&self) -> near_sdk::serde_json::Map<String, Value> {
        let mut fields = near_sdk::serde_json::Map::new();
        fields.insert("origin_asset".into(), json!(self.asset));
        fields.insert("max_amount".into(), json!(self.max_amount.to_string()));
        fields.insert("min_amount".into(), json!(if self.max_usd.is_some() { "1".to_string() } else { MIN_RESCUE.to_string() }));
        if let Some(max_usd) = self.max_usd {
            fields.insert("max_usd".into(), json!(max_usd.to_string()));
            fields.insert("min_usd".into(), json!(MIN_RESCUE.to_string()));
        }
        fields
    }
}

/// The most assets a poke offers: the first and the program's limit of 4 fallbacks.
pub const MAX_OFFERED: usize = 5;

pub fn program_input(i: &ProgramInput) -> String {
    let Some((first, rest)) = i.assets.split_first() else { return String::new() };
    let mut fields = near_sdk::serde_json::Map::new();
    // I4's field order, so an input with one asset is byte for byte I4's.
    fields.insert("v".into(), json!(1));
    fields.insert("user".into(), json!(i.user));
    fields.insert("hl_address".into(), json!(i.hl_address));
    fields.insert("hl_api".into(), json!(i.hl_api));
    fields.insert("trigger".into(), json!(i.trigger.to_string()));
    fields.insert("target".into(), json!(i.target.to_string()));
    let mut asset = first.fields();
    for key in ["max_amount", "min_amount", "origin_asset"] {
        if let Some(value) = asset.remove(key) {
            fields.insert(key.into(), value);
        }
    }
    fields.insert("destination_asset".into(), json!(quote::HYPERLIQUID_USDC));
    fields.insert("refund_to".into(), json!(i.user));
    fields.insert("deposit_type".into(), json!("INTENTS"));
    fields.extend(asset);
    if !rest.is_empty() {
        fields.insert("fallbacks".into(), Value::Array(rest.iter().map(|a| Value::Object(a.fields())).collect()));
    }
    Value::Object(fields).to_string()
}

/// `request_execution`'s arguments, exactly as OutLayer takes them (design §1.2).
pub fn request_args(setup: &PokeSetup, mirror: usize, input: &str, payer: &AccountId) -> Value {
    let secrets_ref = setup.secrets_ref.as_ref().map(|SecretsRef { account_id, profile }| json!({ "account_id": account_id, "profile": profile }));
    json!({
        "source": { "WasmUrl": { "url": setup.program.urls[mirror], "hash": setup.program.sha256, "build_target": setup.program.build_target } },
        "resource_limits": {
            "max_instructions": setup.limits.max_instructions,
            "max_memory_mb": setup.limits.max_memory_mb,
            "max_execution_seconds": setup.limits.max_execution_seconds,
        },
        "input_data": input,
        "secrets_ref": secrets_ref,
        "response_format": "Json",
        "payer_account_id": payer,
        "params": Value::Null,
    })
}

#[near]
impl Vault {
    /// Asks OutLayer to check `user`'s health with the pinned program; a "rescue" answer
    /// then runs every v1 rescue rule in `on_health_result`. Anyone may call it, attaching at
    /// least `get_program().poke_min_deposit` and 300 Tgas. `mirror` picks one of the
    /// program's URLs; they all serve the same hash. Every refusal here costs only gas.
    #[payable]
    pub fn poke(&mut self, user: AccountId, mirror: Option<u8>) -> Promise {
        let refuse = |code: &str| -> ! { env::panic_str(code) };
        let Some(setup) = PokeSetup::load() else { refuse("NOT_POKEABLE: this vault has no program") };
        let mirror = usize::from(mirror.unwrap_or(0));
        if mirror >= setup.program.urls.len() {
            refuse("BAD_MIRROR: the program has no such mirror");
        }
        let Some(account) = self.accounts.get(&user) else { refuse("NO_POLICY: this user has no policy") };
        let (policy, paused, count) = (account.policy.clone(), account.paused, account.rescue_count);
        if !policy.allow_poke {
            refuse("NOT_OPTED_IN: this user's policy doesn't allow pokes");
        }
        if paused {
            refuse("PAUSED: this user has paused rescues");
        }

        let mut state = load_state(&user);
        let now = env::block_timestamp();
        if let Some(pending) = &state.pending {
            if env::block_height().saturating_sub(pending.at_block) < POKE_STALE_BLOCKS {
                refuse("POKE_IN_FLIGHT: a health check for this user is already running");
            }
        }
        let attached = env::attached_deposit();
        if attached.as_yoctonear() > setup.poke_min_deposit.0.saturating_mul(MAX_DEPOSIT_FACTOR) {
            refuse("DEPOSIT_TOO_LARGE: attach at most 4 times get_program().poke_min_deposit");
        }
        if state.last_at_ns > 0 && now.saturating_sub(state.last_at_ns) < POKE_MIN_INTERVAL_NS {
            refuse("POKE_TOO_SOON: at most one health check every 30 s per user");
        }

        // The rules `rescue` would apply, read early so nobody pays for a run that can't end in one.
        let (spent, last_at) = self.window(&user, count, now);
        if last_at.is_some_and(|last| now.saturating_sub(last) < u64::from(policy.cooldown_sec) * SEC_NS) {
            refuse("COOLDOWN: the last rescue was too recent");
        }
        let left_today = policy.max_per_day.saturating_sub(spent);
        if left_today < MIN_RESCUE {
            refuse("OVER_DAILY: less than the smallest rescue is left under the daily cap");
        }
        let allowance = policy.max_per_rescue.min(left_today);
        // Every asset in the user's order with something to spend (for the USD asset, at least
        // the smallest rescue). The vault can't price the others, so the program passes over
        // any that are dust and spends the first that isn't (R-I7).
        let usd_asset = self.assets[0].clone();
        // A USD reserve that is offered holds at least the smallest rescue, so it is never dust:
        // the offer stops there, and nothing after it can be spent.
        let mut offered: Vec<PokeAsset> = vec![];
        for asset in &policy.rescue_assets {
            if offered.len() == MAX_OFFERED {
                break;
            }
            let reserve = self.reserve_of(&user, asset);
            if *asset == usd_asset && reserve >= MIN_RESCUE {
                offered.push(PokeAsset { asset: asset.clone(), max_amount: allowance.min(reserve), max_usd: None });
                break;
            }
            if *asset != usd_asset && reserve > 0 {
                offered.push(PokeAsset { asset: asset.clone(), max_amount: reserve, max_usd: Some(allowance) });
            }
        }
        if offered.is_empty() {
            refuse("INSUFFICIENT_RESERVE: the reserve holds less than the smallest rescue");
        }
        if allowance < MIN_RESCUE {
            refuse("OVER_PER_RESCUE: the limit per rescue is under the smallest rescue");
        }
        if attached.as_yoctonear() < setup.poke_min_deposit.0.max(POKE_HELD.as_yoctonear() + 1) {
            refuse("DEPOSIT_TOO_SMALL: attach at least get_program().poke_min_deposit");
        }
        if env::prepaid_gas() < MIN_POKE_GAS {
            refuse("NOT_ENOUGH_GAS: attach at least 300 Tgas");
        }

        let caller = env::predecessor_account_id();
        let nonce = state.next_nonce;
        state.next_nonce += 1;
        state.last_at_ns = now;
        let forwarded = attached.saturating_sub(POKE_HELD);
        // A stale pending poke moves aside, so its late callback can still settle it. One that
        // was already aside gets its held part back now: its run is long over.
        if let Some(old) = state.pending.take() {
            if let Some(older) = state.stale.replace(old) {
                Promise::new(older.caller).transfer(NearToken::from_yoctonear(older.held)).detach();
            }
        }
        state.pending = Some(Pending { caller: caller.clone(), nonce, at_block: env::block_height(), held: POKE_HELD.as_yoctonear(), forwarded: forwarded.as_yoctonear(), assets: offered.iter().map(|a| a.asset.clone()).collect() });
        save_state(&user, &state);

        let input = program_input(&ProgramInput { user: &user, hl_address: &policy.hl_address, hl_api: &setup.hl_api, trigger: policy.trigger, target: policy.target, assets: &offered });
        let first = &offered[0];
        let mut data = json!({ "user": user, "caller": caller, "nonce": nonce.to_string(), "asset": first.asset, "max_amount": U128(first.max_amount), "max_usd": first.max_usd.map(U128) });
        if offered.len() > 1 {
            data["fallbacks"] = json!(offered[1..].iter().map(|a| a.asset.clone()).collect::<Vec<_>>());
        }
        emit("poke", data);
        let args = near_sdk::serde_json::to_vec(&request_args(&setup, mirror, &input, &caller)).unwrap_or_default();
        Promise::new(setup.outlayer)
            .function_call_weight("request_execution".to_string(), args, forwarded, Gas::from_gas(0), GasWeight(1))
            // All the unreserved gas goes to `request_execution` (design §3.3); the callback has its fixed 80 Tgas.
            .then(Self::ext(env::current_account_id()).with_static_gas(GAS_ON_HEALTH_RESULT).with_unused_gas_weight(0).on_health_result(user, nonce))
    }

    /// Settles a poke (design §3.5). It never panics after clearing the pending poke, so the
    /// poker's money is always settled. A `"rescue"` answer moves money only if the vault's own
    /// reading of the answer agrees (right user and address, fresh, health it recomputes
    /// strictly below the trigger) and every v1 rescue rule passes, `check_rescue` unchanged.
    #[private]
    pub fn on_health_result(&mut self, user: AccountId, nonce: u64) -> PromiseOrValue<bool> {
        let mut state = load_state(&user);
        let pending = if state.pending.as_ref().is_some_and(|p| p.nonce == nonce) {
            state.pending.take()
        } else if state.stale.as_ref().is_some_and(|p| p.nonce == nonce) {
            state.stale.take()
        } else {
            None
        };
        let Some(pending) = pending else {
            emit("poke_unknown", json!({ "user": user, "nonce": nonce.to_string() }));
            return PromiseOrValue::Value(false);
        };
        let refused = env::promise_results_count() != 1 || matches!(env::promise_result_checked(0, 0), Err(near_sdk::PromiseError::Failed));
        if refused {
            // Refused at the door costs the poker nothing, so it doesn't use up the user's 30 s either.
            state.last_at_ns = 0;
        }
        save_state(&user, &state);
        let settle = |refund: u128, event: &str, extra: Value| {
            Promise::new(pending.caller.clone()).transfer(NearToken::from_yoctonear(refund)).detach();
            let mut data = json!({ "user": user, "nonce": nonce.to_string(), "caller": pending.caller, "refunded": U128(refund) });
            if let (Some(data), Some(extra)) = (data.as_object_mut(), extra.as_object()) {
                data.extend(extra.clone());
            }
            emit(event, data);
            PromiseOrValue::Value(false)
        };

        let bytes = match env::promise_results_count() {
            1 => env::promise_result_checked(0, MAX_ANSWER_BYTES),
            _ => Err(near_sdk::PromiseError::Failed),
        };
        let bytes = match bytes {
            Err(near_sdk::PromiseError::Failed) => return settle(pending.held + pending.forwarded, "poke_refused_by_outlayer", json!({})),
            Err(_) => return settle(pending.held, "poke_answer_rejected", json!({ "reason": "ANSWER_TOO_LONG" })),
            Ok(bytes) => bytes,
        };
        // A failed or empty run is unknown, never safe, and moves nothing.
        let answer: Value = near_sdk::serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        if answer.is_null() {
            return settle(pending.held, "poke_failed", json!({}));
        }
        let Some(policy) = self.accounts.get(&user).map(|a| a.policy.clone()) else {
            return settle(pending.held, "poke_answer_rejected", json!({ "reason": "NO_POLICY" }));
        };
        let reading = match read_answer(&answer, &user, &policy.hl_address, env::block_timestamp_ms()) {
            Ok(reading) => reading,
            Err(reason) => return settle(pending.held, "poke_answer_rejected", json!({ "reason": reason })),
        };
        if reading.decision != "rescue" {
            return settle(pending.held, "health_checked", json!({ "health": reading.health_text(), "observed_at_ms": reading.observed_at_ms.to_string(), "decision": reading.decision }));
        }
        // The vault's own health, never the answer's `health` field.
        if !reading.health.is_some_and(|h| h < policy.trigger) {
            return settle(pending.held, "poke_answer_rejected", json!({ "reason": "NOT_BELOW_TRIGGER", "health": reading.health_text() }));
        }
        let request = match rescue_request(&answer, &user) {
            Ok(request) => request,
            Err(reason) => return settle(pending.held, "poke_answer_rejected", json!({ "reason": reason })),
        };
        if !pending.assets.contains(&request.asset) {
            return settle(pending.held, "poke_answer_rejected", json!({ "reason": "WRONG_ASSET" }));
        }
        // The user may have switched pokes off while this one was in flight.
        if !self.accounts.get(&user).is_some_and(|a| a.policy.allow_poke) {
            return settle(pending.held, "poke_rescue_refused", json!({ "code": "NOT_OPTED_IN", "refusal": "NOT_OPTED_IN: this user's policy no longer allows pokes" }));
        }
        match self.check_rescue(&request, None) {
            Err(refusal) => {
                let code = refusal.split(':').next().unwrap_or_default().to_string();
                settle(pending.held, "poke_rescue_refused", json!({ "code": code, "refusal": refusal }))
            }
            Ok(approved) => {
                // Covers the target (design §3.5): the least it delivers lifts health to the
                // target, or it is as large as the caps or the reserve let it be.
                let needed = reading.needed_usd(policy.target);
                let full_size = approved.usd_value.saturating_add(FULL_SIZE_SLACK) >= approved.allowance || request.amount.0 >= approved.balance;
                if approved.min_out_usd < needed && !full_size {
                    return settle(pending.held, "poke_rescue_refused", json!({ "code": "UNDERSIZED", "refusal": "UNDERSIZED: the quote's minimum wouldn't lift health to the target, and a larger rescue was allowed", "needed": U128(needed), "min_out": U128(approved.min_out_usd) }));
                }
                // Nothing is paid for the deposit address inside NEAR Intents; the vault keeps only
                // the new records' storage.
                let back = pending.held.saturating_sub(RESCUE_STORAGE.as_yoctonear());
                if back > 0 {
                    Promise::new(pending.caller.clone()).transfer(NearToken::from_yoctonear(back)).detach();
                }
                PromiseOrValue::Promise(self.send_rescue(request, approved, Some(&pending.caller)))
            }
        }
    }

    /// The user's pending poke, if any: who sent it and in which block.
    pub fn get_pending_poke(&self, user: AccountId) -> Option<near_sdk::serde_json::Value> {
        load_state(&user).pending.map(|p| json!({ "caller": p.caller, "nonce": p.nonce.to_string(), "at_block": p.at_block.to_string(), "asset": p.assets.first(), "assets": p.assets }))
    }
}

/// The largest answer the callback reads. The program keeps its answers under 2048 bytes.
pub const MAX_ANSWER_BYTES: usize = 4096;
/// How old a reading may be when its answer arrives.
pub const MAX_READING_AGE_MS: u64 = 60_000;

/// What the vault itself reads from an answer.
#[derive(Debug, PartialEq)]
pub struct Reading {
    pub decision: String,
    pub observed_at_ms: u64,
    /// `account_value / maintenance_margin`, computed here. `None` when either won't parse or
    /// the margin is 0 or less: unknown, which never rescues.
    pub health: Option<f64>,
    /// The two numbers it rests on, when both parse.
    pub account_value: Option<f64>,
    pub maintenance_margin: Option<f64>,
}

impl Reading {
    fn health_text(&self) -> String {
        self.health.map_or_else(|| "unknown".to_string(), |h| h.to_string())
    }

    /// `target × maintenance_margin − account_value` in USD base units (6 decimals), rounded
    /// up, and 0 when the account already sits at the target. Unknown numbers need everything.
    pub fn needed_usd(&self, target: f64) -> u128 {
        match (self.account_value, self.maintenance_margin) {
            (Some(value), Some(margin)) => {
                let needed = (target * margin - value) * 1_000_000.0;
                if needed.is_finite() { needed.max(0.0).ceil() as u128 } else { u128::MAX }
            }
            _ => u128::MAX,
        }
    }
}

fn decimal(answer: &Value, field: &str) -> Option<f64> {
    let text = answer.get(field)?.as_str()?;
    let ok = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit() || b == b'.' || b == b'-') && text.bytes().filter(|b| *b == b'.').count() <= 1;
    ok.then(|| text.parse::<f64>().ok()).flatten().filter(|v| v.is_finite())
}

/// Checks the answer belongs to this poke and is fresh, and recomputes its health.
pub fn read_answer(answer: &Value, user: &AccountId, hl_address: &str, now_ms: u64) -> Result<Reading, &'static str> {
    if answer.get("v").and_then(Value::as_u64) != Some(1) {
        return Err("BAD_VERSION");
    }
    if answer.get("user").and_then(Value::as_str) != Some(user.as_str()) {
        return Err("WRONG_USER");
    }
    let decision = answer.get("decision").and_then(Value::as_str).unwrap_or_default().to_string();
    if !["rescue", "none", "unknown"].contains(&decision.as_str()) {
        return Err("BAD_DECISION");
    }
    if decision == "unknown" {
        // An unknown answer may carry no reading at all; it moves nothing either way.
        return Ok(Reading { decision, observed_at_ms: 0, health: None, account_value: None, maintenance_margin: None });
    }
    if answer.get("hl_address").and_then(Value::as_str).map(str::to_ascii_lowercase).as_deref() != Some(hl_address) {
        return Err("WRONG_ADDRESS");
    }
    let observed_at_ms = answer.get("observed_at_ms").and_then(Value::as_u64).ok_or("NO_READING_TIME")?;
    if now_ms.abs_diff(observed_at_ms) > MAX_READING_AGE_MS {
        return Err("STALE_READING");
    }
    let (account_value, maintenance_margin) = (decimal(answer, "account_value"), decimal(answer, "maintenance_margin"));
    let health = match (account_value, maintenance_margin) {
        (Some(value), Some(margin)) if margin > 0.0 => Some(value / margin),
        _ => None,
    };
    Ok(Reading { decision, observed_at_ms, health, account_value, maintenance_margin })
}

/// The `rescue` object as `rescue`'s arguments. The user is the poke's, never the answer's;
/// the answer names the token account, which is the asset `nep141:<token>`.
pub(crate) fn rescue_request(answer: &Value, user: &AccountId) -> Result<RescueRequest, &'static str> {
    let r = answer.get("rescue").ok_or("NO_RESCUE")?;
    let text = |field: &str| r.get(field).and_then(Value::as_str).map(str::to_string).ok_or("BAD_RESCUE");
    let account = |field: &str| text(field)?.parse::<AccountId>().map_err(|_| "BAD_RESCUE");
    let amount = text("amount")?.parse::<u128>().map_err(|_| "BAD_RESCUE")?;
    Ok(RescueRequest {
        user: user.clone(),
        asset: format!("nep141:{}", account("token")?),
        amount: U128(amount),
        deposit_address: account("deposit_address")?,
        recipient: text("recipient")?,
        quote_id: text("quote_id")?,
        quote: text("quote")?,
        signature: text("signature")?,
    })
}
