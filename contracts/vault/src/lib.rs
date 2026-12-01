//! Lifeline's reserve vault. README.md describes every method.
//!
//! Each user keeps a reserve here and names one keeper. That keeper can move reserve
//! funds only through `rescue`, and only to a deposit address in a quote 1Click signed for
//! this user's own Hyperliquid account, within the user's caps and cooldown. The keeper's
//! own policy engine runs the same checks first, and this contract doesn't rely on it.

use near_sdk::json_types::{U128, U64};
use near_sdk::serde_json::{json, Value};
use near_sdk::store::{LookupMap, LookupSet, Vector};
use near_sdk::{
    env, ext_contract, near, require, AccountId, BorshStorageKey, Gas, NearToken, PanicOnDefault, Promise,
    PromiseError, PromiseOrValue,
};
use std::collections::BTreeMap;

pub mod poke;
pub mod program;
pub mod quote;
#[cfg(test)]
mod tests;

/// Paid once, by a user's first `set_policy`, for the storage their account takes.
pub const REGISTRATION_DEPOSIT: NearToken = NearToken::from_millinear(50);
/// USDC's `storage_balance_bounds` on mainnet. A token refunds it if the account is already registered.
pub const TOKEN_STORAGE_DEPOSIT: NearToken = NearToken::from_yoctonear(1_250_000_000_000_000_000_000);
const ONE_YOCTO: NearToken = NearToken::from_yoctonear(1);

pub const WARN_RANGE: (f64, f64) = (1.3, 3.0);
pub const TRIGGER_RANGE: (f64, f64) = (1.2, 2.5);
pub const TARGET_MAX: f64 = 4.0;
pub const COOLDOWN_RANGE: (u32, u32) = (30, 3_600);

pub(crate) const SEC_NS: u64 = 1_000_000_000;
const DAY_NS: u64 = 24 * 60 * 60 * SEC_NS;
/// The most rescues a user can have in 24 hours, so the check that reads them stays cheap.
pub const MAX_WINDOW_SCAN: u32 = 200;
pub const MAX_PAGE: u32 = 100;
const MAX_QUOTE_ID_LEN: usize = 128;
const MAX_QUOTE_LEN: usize = 4_096;

const GAS_STORAGE_DEPOSIT: Gas = Gas::from_tgas(10);
const GAS_FT_TRANSFER: Gas = Gas::from_tgas(15);
const GAS_CALLBACK: Gas = Gas::from_tgas(15);
/// Enough for the three receipts a rescue makes plus its own work, so a failed
/// transfer always has the gas to be refunded. The keeper sends 100 Tgas.
pub const MIN_RESCUE_GAS: Gas = Gas::from_tgas(60);
const MIN_WITHDRAW_GAS: Gas = Gas::from_tgas(40);

#[ext_contract(ext_token)]
#[allow(dead_code)]
trait FungibleToken {
    fn ft_transfer(&mut self, receiver_id: AccountId, amount: U128, memo: Option<String>);
    fn storage_deposit(&mut self, account_id: Option<AccountId>, registration_only: Option<bool>);
}

#[derive(BorshStorageKey)]
#[near]
enum StorageKey {
    Accounts,
    Reserves,
    Rescues,
    UsedDeposits,
    Users,
}

/// What a user signs. `get_policy` returns the same fields plus `paused`.
#[near(serializers = [json])]
#[derive(Clone, Debug, PartialEq)]
pub struct PolicyInput {
    pub hl_address: String,
    pub keeper: AccountId,
    pub warn: f64,
    pub trigger: f64,
    pub target: f64,
    pub max_per_rescue: U128,
    pub max_per_day: U128,
    pub cooldown_sec: u32,
    /// v2-beta: may anyone start a health check that can end in a rescue (`poke`)?
    /// Optional, and missing means no: nobody is moved to permissionless rescue silently.
    #[serde(default)]
    pub allow_poke: Option<bool>,
}

#[near(serializers = [json])]
#[derive(Clone, Debug, PartialEq)]
pub struct PolicyView {
    pub hl_address: String,
    pub keeper: AccountId,
    pub warn: f64,
    pub trigger: f64,
    pub target: f64,
    pub max_per_rescue: U128,
    pub max_per_day: U128,
    pub cooldown_sec: u32,
    pub paused: bool,
    pub allow_poke: bool,
}

#[near(serializers = [json])]
#[derive(Clone, Debug, PartialEq)]
pub struct RescueView {
    pub token: AccountId,
    pub amount: U128,
    /// Block time in nanoseconds.
    pub at: U64,
    pub quote_id: String,
    pub deposit_address: AccountId,
    pub recipient: String,
    /// The transfer failed and the amount went back to the reserve.
    pub refunded: bool,
}

#[near(serializers = [borsh])]
#[derive(Clone)]
struct StoredPolicy {
    hl_address: String,
    keeper: AccountId,
    warn: f64,
    trigger: f64,
    target: f64,
    max_per_rescue: u128,
    max_per_day: u128,
    cooldown_sec: u32,
}

#[near(serializers = [borsh])]
struct UserAccount {
    policy: StoredPolicy,
    paused: bool,
    rescue_count: u32,
}

#[near(serializers = [borsh])]
#[derive(Clone)]
struct Rescue {
    token: AccountId,
    amount: u128,
    at: u64,
    quote_id: String,
    deposit_address: AccountId,
    recipient: String,
    refunded: bool,
}

/// What the vault was set up with, for anyone checking it.
#[near(serializers = [json])]
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub tokens: Vec<AccountId>,
    /// The only token rescues pay in. Caps are in its base units.
    pub rescue_token: AccountId,
    /// The key whose signature a rescue's quote needs: 1Click's on mainnet.
    pub quote_signer: String,
    pub destination_asset: String,
    pub max_quote_age_sec: u64,
}

#[near(contract_state)]
#[derive(PanicOnDefault)]
pub struct Vault {
    /// The first is the rescue token; the rest can be deposited and withdrawn.
    tokens: Vec<AccountId>,
    quote_signer: [u8; 32],
    accounts: LookupMap<AccountId, UserAccount>,
    reserves: LookupMap<(AccountId, AccountId), u128>,
    rescues: LookupMap<(AccountId, u32), Rescue>,
    /// Every deposit address ever paid, so no quote can be used twice, by anyone.
    used_deposits: LookupSet<AccountId>,
    users: Vector<AccountId>,
}

#[near]
impl Vault {
    /// `tokens[0]` is the token rescues pay in. `quote_signer` is the key 1Click signs
    /// quotes with (`ed25519:…`); `get_config` shows it so anyone can compare.
    #[init]
    #[private]
    pub fn new(tokens: Vec<AccountId>, quote_signer: String) -> Self {
        require!(!tokens.is_empty(), "the token list is empty");
        let Some(signer) = quote::parse_public_key(&quote_signer) else {
            env::panic_str("quote_signer must be an ed25519 public key");
        };
        let mut unique: Vec<AccountId> = Vec::with_capacity(tokens.len());
        for token in tokens {
            if !unique.contains(&token) {
                unique.push(token);
            }
        }
        Self {
            tokens: unique,
            quote_signer: signer,
            accounts: LookupMap::new(StorageKey::Accounts),
            reserves: LookupMap::new(StorageKey::Reserves),
            rescues: LookupMap::new(StorageKey::Rescues),
            used_deposits: LookupSet::new(StorageKey::UsedDeposits),
            users: Vector::new(StorageKey::Users),
        }
    }

    /// A v2-beta vault: `new`, plus what `poke` hands to OutLayer, checked here and fixed
    /// for life once the vault's key is deleted (docs/v2-design.md §3.2).
    #[init]
    #[private]
    pub fn new_with_program(tokens: Vec<AccountId>, quote_signer: String, setup: program::PokeSetup) -> Self {
        if let Err(problem) = setup.check() {
            env::panic_str(&format!("BAD_SETUP: {problem}"));
        }
        let vault = Self::new(tokens, quote_signer);
        setup.save();
        vault
    }

    /// Saves the caller's policy. The first call registers them and needs 0.05 NEAR for
    /// storage. Later calls need 1 yoctoNEAR, so only a full-access key can change where
    /// rescues go. Anything attached beyond that is returned.
    #[payable]
    pub fn set_policy(&mut self, policy: PolicyInput) {
        let user = env::predecessor_account_id();
        let allow_poke = policy.allow_poke.unwrap_or(false);
        let stored = validate(policy);
        let attached = env::attached_deposit();
        let registered = self.accounts.contains_key(&user);
        let needed = if registered { ONE_YOCTO } else { REGISTRATION_DEPOSIT };
        require!(
            attached >= needed,
            if registered {
                "attach 1 yoctoNEAR: only a full-access key may change a policy"
            } else {
                "attach 0.05 NEAR the first time, for your storage in the vault"
            }
        );

        emit(
            "policy_set",
            json!({ "user": user, "hl_address": stored.hl_address, "keeper": stored.keeper }),
        );
        match self.accounts.get_mut(&user) {
            Some(account) => account.policy = stored,
            None => {
                self.accounts.insert(user.clone(), UserAccount { policy: stored, paused: false, rescue_count: 0 });
                self.users.push(user.clone());
            }
        }

        set_allow_poke(&user, allow_poke);

        let excess = attached.saturating_sub(needed);
        if !excess.is_zero() {
            Promise::new(user).transfer(excess).detach();
        }
    }

    /// Stops rescues at once. Needs no deposit, so any of the user's keys can do it.
    pub fn pause(&mut self) {
        self.set_paused(true);
    }

    #[payable]
    pub fn unpause(&mut self) {
        near_sdk::assert_one_yocto();
        self.set_paused(false);
    }

    /// Credits a deposit made with `ft_transfer_call` to the sender's reserve.
    pub fn ft_on_transfer(&mut self, sender_id: AccountId, amount: U128, msg: String) -> PromiseOrValue<U128> {
        let _ = msg;
        let token = env::predecessor_account_id();
        require!(self.tokens.contains(&token), "UNKNOWN_TOKEN: this vault doesn't hold that token");
        require!(self.accounts.contains_key(&sender_id), "NO_POLICY: set a policy before depositing");
        require!(amount.0 > 0, "the amount must be above 0");

        let key = (sender_id.clone(), token.clone());
        let balance = self.reserve_of(&key);
        let credited = balance.checked_add(amount.0).unwrap_or_else(|| env::panic_str("the reserve would overflow"));
        self.reserves.insert(key, credited);
        emit("deposit", json!({ "user": sender_id, "token": token, "amount": amount }));
        PromiseOrValue::Value(U128(0))
    }

    /// Returns reserve funds to the user's own account. Restored if the transfer fails.
    #[payable]
    pub fn withdraw(&mut self, token: AccountId, amount: U128) -> Promise {
        near_sdk::assert_one_yocto();
        require!(env::prepaid_gas() >= MIN_WITHDRAW_GAS, "attach at least 40 Tgas");
        let user = env::predecessor_account_id();
        require!(amount.0 > 0, "the amount must be above 0");
        let key = (user.clone(), token.clone());
        let balance = self.reserve_of(&key);
        require!(balance >= amount.0, "INSUFFICIENT_RESERVE: the reserve holds less than that");

        self.reserves.insert(key, balance - amount.0);
        emit("withdraw", json!({ "user": user, "token": token, "amount": amount }));
        ext_token::ext(token.clone())
            .with_attached_deposit(ONE_YOCTO)
            .with_static_gas(GAS_FT_TRANSFER)
            .ft_transfer(user.clone(), amount, Some("Lifeline withdrawal".to_string()))
            .then(Self::ext(env::current_account_id()).with_static_gas(GAS_CALLBACK).on_withdraw_transfer(user, token, amount))
    }

    /// Sends `amount` of the user's reserve to a 1Click deposit address, if every rule holds.
    /// `quote` is the text 1Click signed and `signature` its signature: the deposit
    /// address, recipient, amount and refund account are all read from it, so a keeper
    /// can only pay a deposit 1Click quoted for this user's own Hyperliquid account.
    /// Resolves to `true` once the transfer lands, or `false` if it failed and was refunded.
    #[allow(clippy::too_many_arguments)]
    pub fn rescue(
        &mut self,
        user: AccountId,
        token: AccountId,
        amount: U128,
        deposit_address: AccountId,
        recipient: String,
        quote_id: String,
        quote: String,
        signature: String,
    ) -> Promise {
        require!(env::prepaid_gas() >= MIN_RESCUE_GAS, "attach at least 60 Tgas, so a failed transfer can be refunded");
        let request = RescueRequest { user, token, amount, deposit_address, recipient, quote_id, quote, signature };
        match self.check_rescue(&request, Some(&env::predecessor_account_id())) {
            Ok(approved) => self.send_rescue(request, approved, None),
            Err(refusal) => env::panic_str(&refusal),
        }
    }
    #[private]
    pub fn on_rescue_transfer(&mut self, user: AccountId, index: u32) -> bool {
        if transfer_succeeded() {
            return true;
        }
        let key = (user.clone(), index);
        let Some(rescue) = self.rescues.get_mut(&key) else {
            env::panic_str("unknown rescue");
        };
        require!(!rescue.refunded, "this rescue was already refunded");
        rescue.refunded = true;
        let (token, amount, quote_id) = (rescue.token.clone(), rescue.amount, rescue.quote_id.clone());
        let reserve_key = (user.clone(), token.clone());
        let balance = self.reserve_of(&reserve_key);
        self.reserves.insert(reserve_key, balance.saturating_add(amount));
        emit(
            "rescue_refunded",
            json!({ "user": user, "token": token, "amount": U128(amount), "quote_id": quote_id }),
        );
        false
    }

    #[private]
    pub fn on_withdraw_transfer(&mut self, user: AccountId, token: AccountId, amount: U128) -> bool {
        if transfer_succeeded() {
            return true;
        }
        let key = (user.clone(), token.clone());
        let balance = self.reserve_of(&key);
        self.reserves.insert(key, balance.saturating_add(amount.0));
        emit("withdraw_refunded", json!({ "user": user, "token": token, "amount": amount }));
        false
    }

    pub fn get_policy(&self, user: AccountId) -> Option<PolicyView> {
        self.accounts.get(&user).map(|account| {
            let p = &account.policy;
            PolicyView {
                hl_address: p.hl_address.clone(),
                keeper: p.keeper.clone(),
                warn: p.warn,
                trigger: p.trigger,
                target: p.target,
                max_per_rescue: U128(p.max_per_rescue),
                max_per_day: U128(p.max_per_day),
                cooldown_sec: p.cooldown_sec,
                paused: account.paused,
                allow_poke: allows_poke(&user),
            }
        })
    }

    /// Every token in the list, with what the user holds of it.
    pub fn get_reserve(&self, user: AccountId) -> BTreeMap<AccountId, U128> {
        self.tokens
            .iter()
            .map(|token| (token.clone(), U128(self.reserve_of(&(user.clone(), token.clone())))))
            .collect()
    }

    /// The user's rescues, oldest first.
    pub fn get_rescues(&self, user: AccountId, from: Option<u32>, limit: Option<u32>) -> Vec<RescueView> {
        let count = self.accounts.get(&user).map_or(0, |account| account.rescue_count);
        let from = from.unwrap_or(0);
        let end = from.saturating_add(limit.unwrap_or(MAX_PAGE).min(MAX_PAGE)).min(count);
        (from..end)
            .filter_map(|index| self.rescues.get(&(user.clone(), index)))
            .map(|r| RescueView {
                token: r.token.clone(),
                amount: U128(r.amount),
                at: U64(r.at),
                quote_id: r.quote_id.clone(),
                deposit_address: r.deposit_address.clone(),
                recipient: r.recipient.clone(),
                refunded: r.refunded,
            })
            .collect()
    }

    /// Every registered user, in sign-up order, so a keeper can find who to watch.
    pub fn get_users(&self, from: Option<u32>, limit: Option<u32>) -> Vec<AccountId> {
        let from = from.unwrap_or(0);
        let end = from.saturating_add(limit.unwrap_or(MAX_PAGE).min(MAX_PAGE)).min(self.users.len());
        (from..end).filter_map(|index| self.users.get(index).cloned()).collect()
    }

    pub fn get_tokens(&self) -> Vec<AccountId> {
        self.tokens.clone()
    }

    /// How many rescues the user has had, so a reader can start from the newest.
    pub fn get_rescue_count(&self, user: AccountId) -> u32 {
        self.accounts.get(&user).map_or(0, |account| account.rescue_count)
    }

    /// What `poke` hands to OutLayer: the pinned program, its limits, the Hyperliquid API and
    /// the account the request goes to. `None` on a vault made with `new`, which can't be poked.
    pub fn get_program(&self) -> Option<program::PokeSetup> {
        program::PokeSetup::load()
    }

    pub fn get_config(&self) -> Config {
        Config {
            tokens: self.tokens.clone(),
            rescue_token: self.tokens[0].clone(),
            quote_signer: format!("ed25519:{}", near_sdk::bs58::encode(self.quote_signer).into_string()),
            destination_asset: quote::HYPERLIQUID_USDC.to_string(),
            max_quote_age_sec: quote::MAX_QUOTE_AGE_MS / 1000,
        }
    }
}

impl Vault {
    /// Every rule a rescue must pass, in the order `rescue` has always checked them. It
    /// changes nothing and never panics: a refusal comes back as the message `rescue` panics
    /// with. `keeper` is the caller to hold to the policy's keeper, or `None` when the caller
    /// isn't what's being judged.
    pub(crate) fn check_rescue(&self, r: &RescueRequest, keeper: Option<&AccountId>) -> Result<Approved, String> {
        let refuse = |message: &str| Err(message.to_string());
        let (policy, paused, count) = match self.accounts.get(&r.user) {
            Some(account) => (account.policy.clone(), account.paused, account.rescue_count),
            None => return refuse("NO_POLICY: this user has no policy"),
        };
        if keeper.is_some_and(|caller| *caller != policy.keeper) {
            return refuse("NOT_KEEPER: only the keeper this user chose can rescue");
        }
        if paused {
            return refuse("PAUSED: this user has paused rescues");
        }
        if r.token != self.tokens[0] {
            return refuse("UNKNOWN_TOKEN: rescues pay in the vault's first token only");
        }
        if r.recipient.to_ascii_lowercase() != policy.hl_address {
            return refuse("RECIPIENT_MISMATCH: the recipient isn't this user's Hyperliquid address");
        }
        if r.amount.0 == 0 {
            return refuse("the amount must be above 0");
        }
        if r.amount.0 > policy.max_per_rescue {
            return refuse("OVER_PER_RESCUE: over this user's limit per rescue");
        }
        if r.quote_id.is_empty() || r.quote_id.len() > MAX_QUOTE_ID_LEN {
            return refuse("BAD_QUOTE_ID: the quote id must be 1 to 128 characters");
        }
        if self.used_deposits.contains(&r.deposit_address) {
            return refuse("DEPOSIT_REUSED: this deposit address was already paid");
        }
        if r.quote.len() > MAX_QUOTE_LEN {
            return refuse("BAD_QUOTE: the quote is too long");
        }
        if !quote::is_signed(&r.quote, &r.signature, &self.quote_signer) {
            return refuse("BAD_QUOTE: 1Click didn't sign this quote");
        }
        let expected = quote::Expected {
            user: r.user.as_str(),
            token: r.token.as_str(),
            amount: r.amount.0,
            deposit_address: r.deposit_address.as_str(),
            hl_address: &policy.hl_address,
            now_ms: env::block_timestamp_ms(),
        };
        if let Err(problems) = quote::check(&r.quote, &expected) {
            return Err(format!("BAD_QUOTE: {problems}"));
        }

        let now = env::block_timestamp();
        let (spent, last_at) = self.window(&r.user, count, now);
        let total = spent.saturating_add(r.amount.0);
        if total > policy.max_per_day {
            return refuse("OVER_DAILY: over this user's limit per 24 hours");
        }
        if last_at.is_some_and(|last| now.saturating_sub(last) < u64::from(policy.cooldown_sec) * SEC_NS) {
            return refuse("COOLDOWN: the last rescue was too recent");
        }
        let balance = self.reserve_of(&(r.user.clone(), r.token.clone()));
        if balance < r.amount.0 {
            return refuse("INSUFFICIENT_RESERVE: the reserve holds less than that");
        }
        Ok(Approved { hl_address: policy.hl_address, count, balance, now })
    }

    /// Records an approved rescue and sends it. Every change happens before the transfer is
    /// sent; `on_rescue_transfer` undoes them if it fails.
    /// `poker` is who poked, for a rescue a poke started; the event then says so.
    pub(crate) fn send_rescue(&mut self, r: RescueRequest, ok: Approved, poker: Option<&AccountId>) -> Promise {
        let RescueRequest { user, token, amount, deposit_address, quote_id, quote, .. } = r;
        let Approved { hl_address, count, balance, now } = ok;
        self.reserves.insert((user.clone(), token.clone()), balance - amount.0);
        self.rescues.insert(
            (user.clone(), count),
            Rescue {
                token: token.clone(),
                amount: amount.0,
                at: now,
                quote_id: quote_id.clone(),
                deposit_address: deposit_address.clone(),
                recipient: hl_address.clone(),
                refunded: false,
            },
        );
        if let Some(account) = self.accounts.get_mut(&user) {
            account.rescue_count = count + 1;
        }
        self.used_deposits.insert(deposit_address.clone());
        let mut event = json!({
            "user": user,
            "token": token,
            "amount": amount,
            "recipient": hl_address,
            "quote_id": quote_id,
            "deposit_address": deposit_address,
            // quote_id is only the keeper's label; this hash ties the rescue to what 1Click signed.
            "quote_hash": quote::signed_message(&quote),
        });
        if let (Some(poker), Some(fields)) = (poker, event.as_object_mut()) {
            fields.insert("via".into(), json!("poke"));
            fields.insert("caller".into(), json!(poker));
        }
        emit("rescue", event);

        // A 1Click deposit address is a fresh account the token doesn't know yet, and a
        // transfer to an unregistered account fails. Registering an account that already
        // exists costs nothing: the token refunds the deposit.
        ext_token::ext(token.clone())
            .with_attached_deposit(TOKEN_STORAGE_DEPOSIT)
            .with_static_gas(GAS_STORAGE_DEPOSIT)
            .storage_deposit(Some(deposit_address.clone()), Some(true))
            .then(
                ext_token::ext(token)
                    .with_attached_deposit(ONE_YOCTO)
                    .with_static_gas(GAS_FT_TRANSFER)
                    .ft_transfer(deposit_address, amount, Some(format!("Lifeline rescue {quote_id}"))),
            )
            .then(Self::ext(env::current_account_id()).with_static_gas(GAS_CALLBACK).on_rescue_transfer(user, count))
    }

    fn reserve_of(&self, key: &(AccountId, AccountId)) -> u128 {
        self.reserves.get(key).copied().unwrap_or(0)
    }

    fn set_paused(&mut self, paused: bool) {
        let user = env::predecessor_account_id();
        let Some(account) = self.accounts.get_mut(&user) else {
            env::panic_str("NO_POLICY: you have no policy");
        };
        account.paused = paused;
        emit("paused", json!({ "user": user, "paused": paused }));
    }

    /// What the user's rescues of the last 24 hours add up to, and when the latest was.
    /// Refunded rescues moved no money, so they count for neither.
    fn window(&self, user: &AccountId, count: u32, now: u64) -> (u128, Option<u64>) {
        let mut spent: u128 = 0;
        let mut last_at = None;
        let mut scanned = 0;
        for index in (0..count).rev() {
            let Some(rescue) = self.rescues.get(&(user.clone(), index)) else {
                env::panic_str("a rescue record is missing");
            };
            if now.saturating_sub(rescue.at) >= DAY_NS {
                break;
            }
            scanned += 1;
            require!(scanned < MAX_WINDOW_SCAN, "OVER_DAILY: too many rescues in the last 24 hours");
            if !rescue.refunded {
                spent = spent.saturating_add(rescue.amount);
                last_at = last_at.or(Some(rescue.at));
            }
        }
        (spent, last_at)
    }
}

/// A rescue's arguments, as `rescue` takes them.
pub(crate) struct RescueRequest {
    pub user: AccountId,
    pub token: AccountId,
    pub amount: U128,
    pub deposit_address: AccountId,
    pub recipient: String,
    pub quote_id: String,
    pub quote: String,
    pub signature: String,
}

/// What `check_rescue` read while approving, for `send_rescue` to apply.
pub(crate) struct Approved {
    hl_address: String,
    count: u32,
    balance: u128,
    now: u64,
}

/// The opt-in lives under its own key per user, outside the stored policy, so a v1 vault's
/// state still loads. Present means yes.
fn allow_poke_key(user: &AccountId) -> Vec<u8> {
    [b"allow_poke:".as_slice(), user.as_bytes()].concat()
}

pub(crate) fn allows_poke(user: &AccountId) -> bool {
    env::storage_has_key(&allow_poke_key(user))
}

fn set_allow_poke(user: &AccountId, allow: bool) {
    if allow {
        env::storage_write(&allow_poke_key(user), &[1]);
    } else {
        env::storage_remove(&allow_poke_key(user));
    }
}

fn validate(policy: PolicyInput) -> StoredPolicy {
    let hl_address = policy.hl_address.to_ascii_lowercase();
    require!(is_hl_address(&hl_address), "hl_address must be 0x and 40 hex characters");
    require!(in_range(policy.warn, WARN_RANGE), "warn must be from 1.3 to 3.0");
    require!(in_range(policy.trigger, TRIGGER_RANGE), "trigger must be from 1.2 to 2.5");
    require!(policy.trigger < policy.warn, "trigger must be below warn");
    require!(
        policy.target.is_finite() && policy.target > policy.trigger && policy.target <= TARGET_MAX,
        "target must be above trigger and at most 4.0"
    );
    require!(policy.max_per_rescue.0 > 0, "max_per_rescue must be above 0");
    require!(policy.max_per_day.0 >= policy.max_per_rescue.0, "max_per_day must be at least max_per_rescue");
    require!(
        (COOLDOWN_RANGE.0..=COOLDOWN_RANGE.1).contains(&policy.cooldown_sec),
        "cooldown_sec must be from 30 to 3600"
    );
    StoredPolicy {
        hl_address,
        keeper: policy.keeper,
        warn: policy.warn,
        trigger: policy.trigger,
        target: policy.target,
        max_per_rescue: policy.max_per_rescue.0,
        max_per_day: policy.max_per_day.0,
        cooldown_sec: policy.cooldown_sec,
    }
}

fn in_range(value: f64, (min, max): (f64, f64)) -> bool {
    value.is_finite() && value >= min && value <= max
}

fn is_hl_address(value: &str) -> bool {
    value.len() == 42 && value.starts_with("0x") && value[2..].bytes().all(|b| b.is_ascii_hexdigit())
}

/** Whether the one promise this callback waited on succeeded. Its return value isn't needed. */
fn transfer_succeeded() -> bool {
    env::promise_results_count() == 1
        && matches!(env::promise_result_checked(0, 64), Ok(_) | Err(PromiseError::TooLong(_)))
}

/// A NEP-297 event: `EVENT_JSON:{"standard":"lifeline","version":"1.0.0","event":…,"data":[…]}`.
pub(crate) fn emit(event: &str, data: Value) {
    let body = json!({ "standard": "lifeline", "version": "1.0.0", "event": event, "data": [data] });
    env::log_str(&format!("EVENT_JSON:{body}"));
}
