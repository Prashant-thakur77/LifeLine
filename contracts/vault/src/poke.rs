//! v2-beta: `poke` (docs/v2-design.md §3.3). Anyone may ask the vault to check a user's
//! health. The vault refuses for free whatever can't end in a rescue, builds the program's
//! input from chain state alone, and asks OutLayer to run the pinned program.

use crate::program::{PokeSetup, SecretsRef};
use crate::{allows_poke, emit, quote, Vault, VaultExt, SEC_NS};
use near_sdk::json_types::U128;
use near_sdk::serde_json::{json, Value};
use near_sdk::{env, near, AccountId, Gas, GasWeight, NearToken, Promise};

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

    /// Settles a poke. In this version it never rescues: it clears the pending poke and
    /// refunds what the vault held, plus the whole forwarded deposit if OutLayer refused the
    /// request (then NEAR returns it to the vault). Reading the answer and running the v1
    /// rescue rules is C4.
    #[private]
    pub fn on_health_result(&mut self, user: AccountId, nonce: u64) -> bool {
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
            return false;
        };
        let refused = env::promise_results_count() != 1 || matches!(env::promise_result_checked(0, 0), Err(near_sdk::PromiseError::Failed));
        if refused {
            // Refused at the door costs the poker nothing, so it doesn't use up the user's 30 s either.
            state.last_at_ns = 0;
        }
        save_state(&user, &state);
        let refund = pending.held + if refused { pending.forwarded } else { 0 };
        Promise::new(pending.caller.clone()).transfer(NearToken::from_yoctonear(refund)).detach();
        let event = if refused { "poke_refused_by_outlayer" } else { "poke_settled" };
        emit(event, json!({ "user": user, "nonce": nonce.to_string(), "caller": pending.caller, "refunded": U128(refund) }));
        false
    }

    /// The user's pending poke, if any: who sent it and in which block.
    pub fn get_pending_poke(&self, user: AccountId) -> Option<near_sdk::serde_json::Value> {
        load_state(&user).pending.map(|p| json!({ "caller": p.caller, "nonce": p.nonce.to_string(), "at_block": p.at_block.to_string() }))
    }
}
