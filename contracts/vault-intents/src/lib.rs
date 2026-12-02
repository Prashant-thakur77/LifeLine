//! Lifeline's v3 reserve vault: reserves held inside NEAR Intents (docs/v3-intents.md).
//!
//! Each user keeps a reserve here, in NEP-245 balances the vault holds in its own account on
//! the intents verifier (`intents.near` on mainnet), and names one keeper. Only that keeper,
//! or a poke answered by the pinned program (poke.rs), can move reserve funds, and only
//! through a rescue: a transfer inside NEAR Intents to the deposit address of a quote 1Click
//! signed for this user's own Hyperliquid account, within the user's caps and cooldown.
//! The vault keeps its own ledger of who owns what; the intents balance only ever holds at
//! least that much (anyone can add to it without telling the vault).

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
const ONE_YOCTO: NearToken = NearToken::from_yoctonear(1);

pub const WARN_RANGE: (f64, f64) = (1.3, 3.0);
pub const TRIGGER_RANGE: (f64, f64) = (1.2, 2.5);
pub const TARGET_MAX: f64 = 4.0;
pub const COOLDOWN_RANGE: (u32, u32) = (30, 3_600);
/// At most this many reserve assets per vault, and per user's rescue order.
pub const MAX_ASSETS: usize = 8;
pub const MAX_ASSET_LEN: usize = 128;

pub(crate) const SEC_NS: u64 = 1_000_000_000;
const DAY_NS: u64 = 24 * 60 * 60 * SEC_NS;
/// The most rescues a user can have in 24 hours, so the check that reads them stays cheap.
pub const MAX_WINDOW_SCAN: u32 = 200;
pub const MAX_PAGE: u32 = 100;
const MAX_QUOTE_ID_LEN: usize = 128;
const MAX_QUOTE_LEN: usize = 4_096;

/// `mt_transfer` inside the verifier: no cross-contract call of its own.
const GAS_MT_TRANSFER: Gas = Gas::from_tgas(20);
/// `ft_withdraw`: the verifier's `ft_transfer` and its 15 Tgas `ft_resolve_withdraw`.
const GAS_FT_WITHDRAW: Gas = Gas::from_tgas(60);
/// A token's `ft_transfer_call` into the verifier: its `ft_on_transfer` and `ft_resolve_transfer`.
const GAS_FORWARD: Gas = Gas::from_tgas(60);
const GAS_CALLBACK: Gas = Gas::from_tgas(15);
/// Enough for a rescue's two receipts plus its own work, so a failed transfer always has the
/// gas to be credited back.
pub const MIN_RESCUE_GAS: Gas = Gas::from_tgas(60);
const MIN_WITHDRAW_GAS: Gas = Gas::from_tgas(40);
const MIN_WITHDRAW_TO_NEAR_GAS: Gas = Gas::from_tgas(90);

/// The intents verifier's NEP-245 core and its NEP-141 withdrawal ([I] nep245/core.rs:17-32,
/// nep141/withdraw.rs:25-50 in docs/v3-intents.md).
#[ext_contract(ext_intents)]
#[allow(dead_code)]
trait Intents {
    fn mt_transfer(&mut self, receiver_id: AccountId, token_id: String, amount: U128, approval: Option<(AccountId, u64)>, memo: Option<String>);
    fn ft_withdraw(&mut self, token: AccountId, receiver_id: AccountId, amount: U128, memo: Option<String>, msg: Option<String>) -> U128;
}

#[ext_contract(ext_token)]
#[allow(dead_code)]
trait FungibleToken {
    fn ft_transfer_call(&mut self, receiver_id: AccountId, amount: U128, memo: Option<String>, msg: String) -> U128;
}

#[derive(BorshStorageKey)]
#[near]
enum StorageKey {
    Accounts,
    Reserves,
    Totals,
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
    /// In the USD asset's base units (`assets[0]`); other assets count at 1Click's signed price.
    pub max_per_rescue: U128,
    pub max_per_day: U128,
    pub cooldown_sec: u32,
    /// May anyone start a health check that can end in a rescue (`poke`)? Missing means no.
    #[serde(default)]
    pub allow_poke: Option<bool>,
    /// Which assets a rescue may spend, in order. Missing means the USD asset only.
    #[serde(default)]
    pub rescue_assets: Option<Vec<String>>,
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
    pub rescue_assets: Vec<String>,
}

#[near(serializers = [json])]
#[derive(Clone, Debug, PartialEq)]
pub struct RescueView {
    pub asset: String,
    /// In the asset's own base units.
    pub amount: U128,
    /// What it counted against the caps, in the USD asset's base units.
    pub usd_value: U128,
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
    allow_poke: bool,
    rescue_assets: Vec<String>,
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
    asset: String,
    amount: u128,
    usd_value: u128,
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
    /// The intents verifier that holds the reserves: `intents.near` on mainnet.
    pub intents: AccountId,
    /// The NEP-245 token IDs a reserve may hold. The first is the USD asset the caps are in.
    pub assets: Vec<String>,
    pub usd_asset: String,
    /// The key whose signature a rescue's quote needs: 1Click's on mainnet.
    pub quote_signer: String,
    pub destination_asset: String,
    pub deposit_type: String,
    pub max_quote_age_sec: u64,
}

#[near(contract_state)]
#[derive(PanicOnDefault)]
pub struct Vault {
    intents: AccountId,
    assets: Vec<String>,
    quote_signer: [u8; 32],
    accounts: LookupMap<AccountId, UserAccount>,
    reserves: LookupMap<(AccountId, String), u128>,
    /// Every user's reserve of each asset added up: what the vault's intents balance must hold at least.
    totals: LookupMap<String, u128>,
    rescues: LookupMap<(AccountId, u32), Rescue>,
    /// Every deposit address ever paid, so no quote can be used twice, by anyone.
    used_deposits: LookupSet<AccountId>,
    users: Vector<AccountId>,
}

#[near]
impl Vault {
    /// `intents` is the verifier holding the reserves. `assets` are NEP-245 token IDs,
    /// `nep141:<account>`; `assets[0]` is the USD stablecoin the caps are counted in.
    /// `quote_signer` is the key 1Click signs quotes with (`ed25519:…`). With `setup` the
    /// vault can be poked (v2-beta's PokeSetup, checked the same way).
    #[init]
    #[private]
    pub fn new(intents: AccountId, assets: Vec<String>, quote_signer: String, setup: Option<program::PokeSetup>) -> Self {
        require!(!assets.is_empty() && assets.len() <= MAX_ASSETS, "BAD_ASSETS: list 1 to 8 assets");
        for (i, asset) in assets.iter().enumerate() {
            require!(nep141_token(asset).is_some(), "BAD_ASSETS: every asset is nep141:<account>, at most 128 bytes");
            require!(!assets[..i].contains(asset), "BAD_ASSETS: an asset is listed twice");
        }
        let Some(signer) = quote::parse_public_key(&quote_signer) else {
            env::panic_str("quote_signer must be an ed25519 public key");
        };
        if let Some(setup) = setup {
            if let Err(problem) = setup.check() {
                env::panic_str(&format!("BAD_SETUP: {problem}"));
            }
            setup.save();
        }
        Self {
            intents,
            assets,
            quote_signer: signer,
            accounts: LookupMap::new(StorageKey::Accounts),
            reserves: LookupMap::new(StorageKey::Reserves),
            totals: LookupMap::new(StorageKey::Totals),
            rescues: LookupMap::new(StorageKey::Rescues),
            used_deposits: LookupSet::new(StorageKey::UsedDeposits),
            users: Vector::new(StorageKey::Users),
        }
    }

    /// Saves the caller's policy. The first call registers them and needs 0.05 NEAR for
    /// storage. Later calls need 1 yoctoNEAR, so only a full-access key can change where
    /// rescues go. Anything attached beyond that is returned.
    #[payable]
    pub fn set_policy(&mut self, policy: PolicyInput) {
        let user = env::predecessor_account_id();
        let stored = validate(policy, &self.assets);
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
            json!({ "user": user, "hl_address": stored.hl_address, "keeper": stored.keeper, "allow_poke": stored.allow_poke, "rescue_assets": stored.rescue_assets }),
        );
        match self.accounts.get_mut(&user) {
            Some(account) => account.policy = stored,
            None => {
                self.accounts.insert(user.clone(), UserAccount { policy: stored, paused: false, rescue_count: 0 });
                self.users.push(user.clone());
            }
        }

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

    /// The native deposit: the user calls `mt_transfer_call` on the verifier with this vault as
    /// the receiver. Only the verifier may call this. Each listed asset is credited to the
    /// sender's reserve if they have a policy; anything else is handed back (the returned
    /// amounts), and the verifier refunds it. It never panics after crediting.
    pub fn mt_on_transfer(&mut self, sender_id: AccountId, previous_owner_ids: Vec<AccountId>, token_ids: Vec<String>, amounts: Vec<U128>, msg: String) -> PromiseOrValue<Vec<U128>> {
        let _ = (previous_owner_ids, msg);
        require!(env::predecessor_account_id() == self.intents, "NOT_INTENTS: only the intents verifier can deposit here");
        require!(token_ids.len() == amounts.len(), "the token and amount lists differ in length");
        let registered = self.accounts.contains_key(&sender_id);
        let unused = token_ids
            .iter()
            .zip(amounts.iter())
            .map(|(asset, amount)| {
                if registered && amount.0 > 0 && self.assets.contains(asset) {
                    self.credit(&sender_id, asset, amount.0);
                    emit("deposit", json!({ "user": sender_id, "asset": asset, "amount": amount, "via": "intents" }));
                    U128(0)
                } else {
                    *amount
                }
            })
            .collect();
        PromiseOrValue::Value(unused)
    }

    /// The plain-wallet deposit: `ft_transfer_call` to this vault, as with v1. The vault forwards
    /// the tokens into its own intents balance and credits only what the verifier accepted; the
    /// token returns the rest to the user.
    pub fn ft_on_transfer(&mut self, sender_id: AccountId, amount: U128, msg: String) -> PromiseOrValue<U128> {
        let _ = msg;
        let token = env::predecessor_account_id();
        let asset = format!("nep141:{token}");
        require!(self.assets.contains(&asset), "UNKNOWN_ASSET: this vault doesn't hold that token");
        require!(self.accounts.contains_key(&sender_id), "NO_POLICY: set a policy before depositing");
        require!(amount.0 > 0, "the amount must be above 0");
        PromiseOrValue::Promise(
            ext_token::ext(token)
                .with_attached_deposit(ONE_YOCTO)
                .with_static_gas(GAS_FORWARD)
                .ft_transfer_call(self.intents.clone(), amount, Some("Lifeline reserve".to_string()), String::new())
                .then(Self::ext(env::current_account_id()).with_static_gas(GAS_CALLBACK).on_forwarded(sender_id, asset, amount)),
        )
    }

    /// Credits what the verifier accepted of a forwarded deposit; the rest goes back to the user.
    #[private]
    pub fn on_forwarded(&mut self, user: AccountId, asset: String, amount: U128) -> U128 {
        // A failed `ft_transfer_call` counts as nothing used: the token refunds the user from the
        // vault's own NEP-141 balance, which holds this deposit unless the verifier took it and the
        // token's own resolve then failed (it has a fixed 5 Tgas; the vault sends 60).
        let used = match single_result() {
            Some(Ok(bytes)) => near_sdk::serde_json::from_slice::<U128>(&bytes).map_or(0, |used| used.0.min(amount.0)),
            _ => 0,
        };
        if used > 0 {
            self.credit(&user, &asset, used);
            emit("deposit", json!({ "user": user, "asset": asset, "amount": U128(used), "via": "nep141" }));
        }
        U128(amount.0 - used)
    }

    /// Returns reserve funds to the user, any time: into their own intents account by default,
    /// or with `to_near` to their NEAR account (they must be registered with the token).
    /// Whatever doesn't arrive is credited back.
    #[payable]
    pub fn withdraw(&mut self, asset: String, amount: U128, to_near: Option<bool>) -> Promise {
        near_sdk::assert_one_yocto();
        let to_near = to_near.unwrap_or(false);
        require!(env::prepaid_gas() >= if to_near { MIN_WITHDRAW_TO_NEAR_GAS } else { MIN_WITHDRAW_GAS }, "attach at least 40 Tgas, or 90 to withdraw to NEAR");
        let user = env::predecessor_account_id();
        require!(amount.0 > 0, "the amount must be above 0");
        let balance = self.reserve_of(&user, &asset);
        require!(balance >= amount.0, "INSUFFICIENT_RESERVE: the reserve holds less than that");

        self.debit(&user, &asset, amount.0);
        emit("withdraw", json!({ "user": user, "asset": asset, "amount": amount, "to": if to_near { "near" } else { "intents" } }));
        let memo = Some("Lifeline withdrawal".to_string());
        let send = if to_near {
            let token = nep141_token(&asset).unwrap_or_else(|| env::panic_str("this asset can't be withdrawn to NEAR"));
            ext_intents::ext(self.intents.clone()).with_attached_deposit(ONE_YOCTO).with_static_gas(GAS_FT_WITHDRAW).ft_withdraw(token, user.clone(), amount, memo, None)
        } else {
            ext_intents::ext(self.intents.clone()).with_attached_deposit(ONE_YOCTO).with_static_gas(GAS_MT_TRANSFER).mt_transfer(user.clone(), asset.clone(), amount, None, memo)
        };
        send.then(Self::ext(env::current_account_id()).with_static_gas(GAS_CALLBACK).on_withdraw(user, asset, amount, to_near))
    }

    /// Credits back what a withdrawal didn't deliver: all of a failed transfer, or what
    /// `ft_withdraw` says it didn't withdraw. Returns what arrived.
    #[private]
    pub fn on_withdraw(&mut self, user: AccountId, asset: String, amount: U128, to_near: bool) -> U128 {
        // Only a known shortfall is credited back: an answer that can't be read counts as delivered.
        let delivered = match single_result() {
            Some(Ok(bytes)) if to_near => near_sdk::serde_json::from_slice::<U128>(&bytes).map_or(amount.0, |sent| sent.0.min(amount.0)),
            Some(Ok(_)) => amount.0,
            _ => 0,
        };
        let back = amount.0 - delivered;
        if back > 0 {
            self.credit(&user, &asset, back);
            emit("withdraw_refunded", json!({ "user": user, "asset": asset, "amount": U128(back) }));
        }
        U128(delivered)
    }

    /// Pays `amount` of the user's reserve of `asset`, inside NEAR Intents, to a 1Click deposit
    /// address, if every rule holds. `quote` is the text 1Click signed and `signature` its
    /// signature: the deposit address, recipient, asset, amount and refund account are all read
    /// from it. Resolves to `true` once the transfer lands, or `false` if it failed and the
    /// reserve was credited back.
    #[allow(clippy::too_many_arguments)]
    pub fn rescue(
        &mut self,
        user: AccountId,
        asset: String,
        amount: U128,
        deposit_address: AccountId,
        recipient: String,
        quote_id: String,
        quote: String,
        signature: String,
    ) -> Promise {
        require!(env::prepaid_gas() >= MIN_RESCUE_GAS, "attach at least 60 Tgas, so a failed transfer can be credited back");
        let request = RescueRequest { user, asset, amount, deposit_address, recipient, quote_id, quote, signature };
        match self.check_rescue(&request, Some(&env::predecessor_account_id())) {
            Ok(approved) => self.send_rescue(request, approved, None),
            Err(refusal) => env::panic_str(&refusal),
        }
    }

    #[private]
    pub fn on_rescue_transfer(&mut self, user: AccountId, index: u32) -> bool {
        if matches!(single_result(), Some(Ok(_))) {
            return true;
        }
        let key = (user.clone(), index);
        let Some(rescue) = self.rescues.get_mut(&key) else {
            env::panic_str("unknown rescue");
        };
        require!(!rescue.refunded, "this rescue was already refunded");
        rescue.refunded = true;
        let (asset, amount, quote_id) = (rescue.asset.clone(), rescue.amount, rescue.quote_id.clone());
        self.credit(&user, &asset, amount);
        emit("rescue_refunded", json!({ "user": user, "asset": asset, "amount": U128(amount), "quote_id": quote_id }));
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
                allow_poke: p.allow_poke,
                rescue_assets: p.rescue_assets.clone(),
            }
        })
    }

    /// Every asset in the list, with what the user holds of it.
    pub fn get_reserve(&self, user: AccountId) -> BTreeMap<String, U128> {
        self.assets.iter().map(|asset| (asset.clone(), U128(self.reserve_of(&user, asset)))).collect()
    }

    /// Every user's reserve of each asset, added up. The vault's balance on the verifier
    /// (`mt_balance_of(vault, asset)`) is at least this.
    pub fn get_totals(&self) -> BTreeMap<String, U128> {
        self.assets.iter().map(|asset| (asset.clone(), U128(self.totals.get(asset).copied().unwrap_or(0)))).collect()
    }

    /// The user's rescues, oldest first.
    pub fn get_rescues(&self, user: AccountId, from: Option<u32>, limit: Option<u32>) -> Vec<RescueView> {
        let count = self.accounts.get(&user).map_or(0, |account| account.rescue_count);
        let from = from.unwrap_or(0);
        let end = from.saturating_add(limit.unwrap_or(MAX_PAGE).min(MAX_PAGE)).min(count);
        (from..end)
            .filter_map(|index| self.rescues.get(&(user.clone(), index)))
            .map(|r| RescueView {
                asset: r.asset.clone(),
                amount: U128(r.amount),
                usd_value: U128(r.usd_value),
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

    pub fn get_assets(&self) -> Vec<String> {
        self.assets.clone()
    }

    /// How many rescues the user has had, so a reader can start from the newest.
    pub fn get_rescue_count(&self, user: AccountId) -> u32 {
        self.accounts.get(&user).map_or(0, |account| account.rescue_count)
    }

    /// What `poke` hands to OutLayer. `None` on a vault set up without one, which can't be poked.
    pub fn get_program(&self) -> Option<program::PokeSetup> {
        program::PokeSetup::load()
    }

    pub fn get_config(&self) -> Config {
        Config {
            intents: self.intents.clone(),
            assets: self.assets.clone(),
            usd_asset: self.assets[0].clone(),
            quote_signer: format!("ed25519:{}", near_sdk::bs58::encode(self.quote_signer).into_string()),
            destination_asset: quote::HYPERLIQUID_USDC.to_string(),
            deposit_type: "INTENTS".to_string(),
            max_quote_age_sec: quote::MAX_QUOTE_AGE_MS / 1000,
        }
    }
}

impl Vault {
    /// Every rule a rescue must pass. It changes nothing and never panics: a refusal comes
    /// back as the message `rescue` panics with. `keeper` is the caller to hold to the
    /// policy's keeper, or `None` when the caller isn't what's being judged (a poke).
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
        if !self.assets.contains(&r.asset) {
            return refuse("UNKNOWN_ASSET: this vault doesn't hold that asset");
        }
        if !policy.rescue_assets.contains(&r.asset) {
            return refuse("ASSET_NOT_ALLOWED: this user's policy doesn't let a rescue spend that asset");
        }
        if r.recipient.to_ascii_lowercase() != policy.hl_address {
            return refuse("RECIPIENT_MISMATCH: the recipient isn't this user's Hyperliquid address");
        }
        if r.amount.0 == 0 {
            return refuse("the amount must be above 0");
        }
        let usd_asset = r.asset == self.assets[0];
        if usd_asset && r.amount.0 > policy.max_per_rescue {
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
            asset: &r.asset,
            usd_asset,
            // A keeper chose this quote; a poke's comes from the pinned program, which adds no app fee.
            need_usd_price: keeper.is_some() && !usd_asset,
            amount: r.amount.0,
            deposit_address: r.deposit_address.as_str(),
            hl_address: &policy.hl_address,
            now_ms: env::block_timestamp_ms(),
        };
        let quoted = quote::check(&r.quote, &expected).map_err(|problems| format!("BAD_QUOTE: {problems}"))?;
        let usd_value = if usd_asset { r.amount.0 } else { quoted.value_in_usd() };
        if usd_value > policy.max_per_rescue {
            return refuse("OVER_PER_RESCUE: over this user's limit per rescue");
        }

        let now = env::block_timestamp();
        let (spent, last_at) = self.window(&r.user, count, now);
        if spent.saturating_add(usd_value) > policy.max_per_day {
            return refuse("OVER_DAILY: over this user's limit per 24 hours");
        }
        if last_at.is_some_and(|last| now.saturating_sub(last) < u64::from(policy.cooldown_sec) * SEC_NS) {
            return refuse("COOLDOWN: the last rescue was too recent");
        }
        let balance = self.reserve_of(&r.user, &r.asset);
        if balance < r.amount.0 {
            return refuse("INSUFFICIENT_RESERVE: the reserve holds less than that");
        }
        let allowance = policy.max_per_rescue.min(policy.max_per_day.saturating_sub(spent));
        Ok(Approved { hl_address: policy.hl_address, count, balance, now, usd_value, allowance, min_out_usd: quoted.min_out_usd() })
    }

    /// Records an approved rescue and sends it inside the verifier. Every change happens
    /// before the transfer is sent; `on_rescue_transfer` undoes them if it fails. `poker` is
    /// who poked, for a rescue a poke started; the event then says so.
    pub(crate) fn send_rescue(&mut self, r: RescueRequest, ok: Approved, poker: Option<&AccountId>) -> Promise {
        let RescueRequest { user, asset, amount, deposit_address, quote_id, quote, .. } = r;
        self.debit(&user, &asset, amount.0);
        self.rescues.insert(
            (user.clone(), ok.count),
            Rescue {
                asset: asset.clone(),
                amount: amount.0,
                usd_value: ok.usd_value,
                at: ok.now,
                quote_id: quote_id.clone(),
                deposit_address: deposit_address.clone(),
                recipient: ok.hl_address.clone(),
                refunded: false,
            },
        );
        if let Some(account) = self.accounts.get_mut(&user) {
            account.rescue_count = ok.count + 1;
        }
        self.used_deposits.insert(deposit_address.clone());
        let mut event = json!({
            "user": user,
            "asset": asset,
            "amount": amount,
            "usd_value": U128(ok.usd_value),
            "recipient": ok.hl_address,
            "quote_id": quote_id,
            "deposit_address": deposit_address,
            // quote_id is only a label; this hash ties the rescue to what 1Click signed.
            "quote_hash": quote::signed_message(&quote),
        });
        if let (Some(poker), Some(fields)) = (poker, event.as_object_mut()) {
            fields.insert("via".into(), json!("poke"));
            fields.insert("caller".into(), json!(poker));
        }
        emit("rescue", event);

        // Inside the verifier the deposit address needs no registration: it is created on receipt.
        ext_intents::ext(self.intents.clone())
            .with_attached_deposit(ONE_YOCTO)
            .with_static_gas(GAS_MT_TRANSFER)
            .mt_transfer(deposit_address, asset, amount, None, Some(format!("Lifeline rescue {quote_id}")))
            .then(Self::ext(env::current_account_id()).with_static_gas(GAS_CALLBACK).on_rescue_transfer(user, ok.count))
    }

    pub(crate) fn reserve_of(&self, user: &AccountId, asset: &str) -> u128 {
        self.reserves.get(&(user.clone(), asset.to_string())).copied().unwrap_or(0)
    }

    fn credit(&mut self, user: &AccountId, asset: &str, amount: u128) {
        let balance = self.reserve_of(user, asset);
        let credited = balance.checked_add(amount).unwrap_or_else(|| env::panic_str("the reserve would overflow"));
        self.reserves.insert((user.clone(), asset.to_string()), credited);
        let total = self.totals.get(asset).copied().unwrap_or(0);
        self.totals.insert(asset.to_string(), total.saturating_add(amount));
    }

    /// The caller has checked the balance covers `amount`.
    fn debit(&mut self, user: &AccountId, asset: &str, amount: u128) {
        let balance = self.reserve_of(user, asset);
        self.reserves.insert((user.clone(), asset.to_string()), balance - amount);
        let total = self.totals.get(asset).copied().unwrap_or(0);
        self.totals.insert(asset.to_string(), total.saturating_sub(amount));
    }

    fn set_paused(&mut self, paused: bool) {
        let user = env::predecessor_account_id();
        let Some(account) = self.accounts.get_mut(&user) else {
            env::panic_str("NO_POLICY: you have no policy");
        };
        account.paused = paused;
        emit("paused", json!({ "user": user, "paused": paused }));
    }

    /// What the user's rescues of the last 24 hours add up to in USD, and when the latest was.
    /// Refunded rescues moved no money, so they count for neither.
    pub(crate) fn window(&self, user: &AccountId, count: u32, now: u64) -> (u128, Option<u64>) {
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
                spent = spent.saturating_add(rescue.usd_value);
                last_at = last_at.or(Some(rescue.at));
            }
        }
        (spent, last_at)
    }
}

/// A rescue's arguments, as `rescue` takes them.
pub(crate) struct RescueRequest {
    pub user: AccountId,
    pub asset: String,
    pub amount: U128,
    pub deposit_address: AccountId,
    pub recipient: String,
    pub quote_id: String,
    pub quote: String,
    pub signature: String,
}

/// What `check_rescue` read while approving, for `send_rescue` and a poke's size check.
pub(crate) struct Approved {
    hl_address: String,
    count: u32,
    /// The user's reserve of the rescue's asset.
    pub balance: u128,
    now: u64,
    /// What the rescue counts against the caps, in USD base units.
    pub usd_value: u128,
    /// The most a rescue could have counted: min(per rescue, left today).
    pub allowance: u128,
    /// The least the quote delivers to Hyperliquid, in USD base units.
    pub min_out_usd: u128,
}

/// `nep141:<account>` into the account, if it is one and the ID is at most 128 bytes.
pub(crate) fn nep141_token(asset: &str) -> Option<AccountId> {
    if asset.len() > MAX_ASSET_LEN {
        return None;
    }
    asset.strip_prefix("nep141:")?.parse().ok()
}

fn validate(policy: PolicyInput, assets: &[String]) -> StoredPolicy {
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
    let rescue_assets = policy.rescue_assets.unwrap_or_else(|| vec![assets[0].clone()]);
    require!(!rescue_assets.is_empty() && rescue_assets.len() <= MAX_ASSETS, "rescue_assets must list 1 to 8 assets");
    for (i, asset) in rescue_assets.iter().enumerate() {
        require!(assets.contains(asset), "rescue_assets may only list this vault's assets");
        require!(!rescue_assets[..i].contains(asset), "rescue_assets lists an asset twice");
    }
    StoredPolicy {
        hl_address,
        keeper: policy.keeper,
        warn: policy.warn,
        trigger: policy.trigger,
        target: policy.target,
        max_per_rescue: policy.max_per_rescue.0,
        max_per_day: policy.max_per_day.0,
        cooldown_sec: policy.cooldown_sec,
        allow_poke: policy.allow_poke.unwrap_or(false),
        rescue_assets,
    }
}

fn in_range(value: f64, (min, max): (f64, f64)) -> bool {
    value.is_finite() && value >= min && value <= max
}

fn is_hl_address(value: &str) -> bool {
    value.len() == 42 && value.starts_with("0x") && value[2..].bytes().all(|b| b.is_ascii_hexdigit())
}

/// The result of the one promise a callback waited on, read up to 64 bytes: `None` if there
/// isn't exactly one, `Err` if it failed. A longer success counts as success with no bytes.
fn single_result() -> Option<Result<Vec<u8>, ()>> {
    if env::promise_results_count() != 1 {
        return None;
    }
    Some(match env::promise_result_checked(0, 64) {
        Ok(bytes) => Ok(bytes),
        Err(PromiseError::TooLong(_)) => Ok(Vec::new()),
        Err(_) => Err(()),
    })
}

/// A NEP-297 event: `EVENT_JSON:{"standard":"lifeline","version":"3.0.0","event":…,"data":[…]}`.
pub(crate) fn emit(event: &str, data: Value) {
    let body = json!({ "standard": "lifeline", "version": "3.0.0", "event": event, "data": [data] });
    env::log_str(&format!("EVENT_JSON:{body}"));
}
