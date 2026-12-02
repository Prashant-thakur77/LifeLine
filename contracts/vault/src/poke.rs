//! v2-beta: `poke` (docs/v2-design.md §3.3). Anyone may ask the vault to check a user's
//! health. The vault refuses for free whatever can't end in a rescue, builds the program's
//! input from chain state alone, and asks OutLayer to run the pinned program.

use crate::program::{PokeSetup, SecretsRef};
use crate::{allows_poke, emit, quote, Vault, VaultExt, SEC_NS};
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
pub const GAS_ON_HEALTH_RESULT: Gas = Gas::from_tgas(80);
/// Held by the vault from each poke: the deposit address's token storage a rescue pays,
/// and the pending record's own storage. Refunded when no rescue is sent.
pub const POKE_HELD: NearToken = NearToken::from_yoctonear(crate::TOKEN_STORAGE_DEPOSIT.as_yoctonear() + 1_000_000_000_000_000_000_000);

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
}

fn state_key(user: &AccountId) -> Vec<u8> {
    [b"poke:".as_slice(), user.as_bytes()].concat()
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

/// What the program reads on stdin (design §3.3 and v2-status.md, "Input"). Every field
/// comes from the vault: the poker chooses nothing but which mirror to fetch the program from.
pub fn program_input(user: &AccountId, hl_address: &str, hl_api: &str, trigger: f64, target: f64, max_amount: u128, token: &AccountId) -> String {
    json!({
        "v": 1,
        "user": user,
        "hl_address": hl_address,
        "hl_api": hl_api,
        "trigger": trigger.to_string(),
        "target": target.to_string(),
        "max_amount": max_amount.to_string(),
        "min_amount": MIN_RESCUE.to_string(),
        "origin_asset": format!("nep141:{token}"),
        "destination_asset": quote::HYPERLIQUID_USDC,
        "refund_to": user,
    })
    .to_string()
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
        if !allows_poke(&user) {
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
        let token = self.tokens[0].clone();
        let reserve = self.reserve_of(&(user.clone(), token.clone()));
        if reserve < MIN_RESCUE {
            refuse("INSUFFICIENT_RESERVE: the reserve holds less than the smallest rescue");
        }
        let max_amount = policy.max_per_rescue.min(left_today).min(reserve);
        if max_amount < MIN_RESCUE {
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
        state.pending = Some(Pending { caller: caller.clone(), nonce, at_block: env::block_height(), held: POKE_HELD.as_yoctonear(), forwarded: forwarded.as_yoctonear() });
        save_state(&user, &state);

        let input = program_input(&user, &policy.hl_address, &setup.hl_api, policy.trigger, policy.target, max_amount, &token);
        emit("poke", json!({ "user": user, "caller": caller, "nonce": nonce.to_string(), "max_amount": U128(max_amount) }));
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
        // The user may have switched pokes off while this one was in flight.
        if !allows_poke(&user) {
            return settle(pending.held, "poke_rescue_refused", json!({ "code": "NOT_OPTED_IN", "refusal": "NOT_OPTED_IN: this user's policy no longer allows pokes" }));
        }
        match self.check_rescue(&request, None) {
            Err(refusal) => {
                let code = refusal.split(':').next().unwrap_or_default().to_string();
                settle(pending.held, "poke_rescue_refused", json!({ "code": code, "refusal": refusal }))
            }
            Ok(approved) => {
                // The rescue pays the deposit address's token storage from what the poke held.
                let held_back = pending.held.saturating_sub(crate::TOKEN_STORAGE_DEPOSIT.as_yoctonear());
                if held_back > 0 {
                    Promise::new(pending.caller.clone()).transfer(NearToken::from_yoctonear(held_back)).detach();
                }
                PromiseOrValue::Promise(self.send_rescue(request, approved, Some(&pending.caller)))
            }
        }
    }

    /// The user's pending poke, if any: who sent it and in which block.
    pub fn get_pending_poke(&self, user: AccountId) -> Option<near_sdk::serde_json::Value> {
        load_state(&user).pending.map(|p| json!({ "caller": p.caller, "nonce": p.nonce.to_string(), "at_block": p.at_block.to_string() }))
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
}

impl Reading {
    fn health_text(&self) -> String {
        self.health.map_or_else(|| "unknown".to_string(), |h| h.to_string())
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
        return Ok(Reading { decision, observed_at_ms: 0, health: None });
    }
    if answer.get("hl_address").and_then(Value::as_str).map(str::to_ascii_lowercase).as_deref() != Some(hl_address) {
        return Err("WRONG_ADDRESS");
    }
    let observed_at_ms = answer.get("observed_at_ms").and_then(Value::as_u64).ok_or("NO_READING_TIME")?;
    if now_ms.abs_diff(observed_at_ms) > MAX_READING_AGE_MS {
        return Err("STALE_READING");
    }
    let health = match (decimal(answer, "account_value"), decimal(answer, "maintenance_margin")) {
        (Some(value), Some(margin)) if margin > 0.0 => Some(value / margin),
        _ => None,
    };
    Ok(Reading { decision, observed_at_ms, health })
}

/// The `rescue` object as `rescue`'s arguments. The user is the poke's, never the answer's.
pub(crate) fn rescue_request(answer: &Value, user: &AccountId) -> Result<RescueRequest, &'static str> {
    let r = answer.get("rescue").ok_or("NO_RESCUE")?;
    let text = |field: &str| r.get(field).and_then(Value::as_str).map(str::to_string).ok_or("BAD_RESCUE");
    let account = |field: &str| text(field)?.parse::<AccountId>().map_err(|_| "BAD_RESCUE");
    let amount = text("amount")?.parse::<u128>().map_err(|_| "BAD_RESCUE")?;
    Ok(RescueRequest {
        user: user.clone(),
        token: account("token")?,
        amount: U128(amount),
        deposit_address: account("deposit_address")?,
        recipient: text("recipient")?,
        quote_id: text("quote_id")?,
        quote: text("quote")?,
        signature: text("signature")?,
    })
}
