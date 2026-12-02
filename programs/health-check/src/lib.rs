//! Lifeline v2-beta's health-check program: the code OutLayer will run in a TEE when
//! someone pokes the vault (docs/v2-design.md, §2 and §3.5).
//!
//! One run reads the user's Hyperliquid health and margin mode (requests 1–2). Under the
//! trigger, it prices a rescue with a dry 1Click quote (request 4), sizes it, gets the
//! quote the vault will check (request 5, or on testnet a stand-in quote it signs itself),
//! reads health again (request 3), and answers `rescue` with everything the vault's
//! `rescue` checks. Anything that fails or doesn't add up is `unknown`, which never rescues.
//!
//! For the v3 vault (docs/v3-intents.md §4) the input may also carry `deposit_type`
//! (`INTENTS` quotes a deposit and refund inside NEAR Intents) and `max_usd`/`min_usd`
//! (a reserve in another asset, such as wNEAR, sized in dollars and priced by its dry
//! quote). Without them a run is exactly v2-beta's.
//!
//! `fallbacks` lists further assets the user's reserve holds, in the user's order. When
//! an asset is dust (its whole reserve is worth less than the smallest rescue, or 1Click
//! says the amount is too low to quote), the run skips it and prices the next one; any
//! other failure is still `unknown`. Without `fallbacks` a run is as before.

#[cfg(target_os = "wasi")]
pub mod http;
pub mod health;
pub mod number;
pub mod oneclick;
pub mod read;
pub mod signed;
pub mod sizing;
pub mod stand_in;

use ed25519_dalek::VerifyingKey;
use health::Snapshot;
use number::to_number;
use oneclick::{get_quote, get_quote_as, Ask, DepositType, Quoter};
use read::{read_account, read_health, Info, Unknown};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use sizing::{size_rescue, SizingInput, SizingPolicy};

/// The answer format's version, the `v` the vault checks (docs/v2-design.md §3.5).
pub const ANSWER_VERSION: u64 = 1;
/// The vault's deposit for a poke covers an answer up to this size (§1.5, `output_len`).
pub const MAX_ANSWER_BYTES: usize = 2048;
/// Hyperliquid USDC has 8 decimals: 1Click's `withdrawFee` is in these units.
const HYPERLIQUID_UNITS: f64 = 100_000_000.0;
/// Native USDC on NEAR mainnet. The dry quote that prices 1Click's fee always asks for
/// it: 1Click has no testnet and doesn't list the testnet stand-in token, and the fee on
/// this route is the same.
pub const FEE_QUOTE_ASSET: &str = "nep141:17208628f84f5d6ad33f0da3bbbeb27ffcb398eac501a31bd6ad2011e36133a1";
/// The refund account of the fee's dry quote in testnet mode. 1Click refuses a quote
/// whose refund account doesn't exist on mainnet (checked on 30 November 2026:
/// `soham-lifeline.testnet` gave HTTP 400), and testnet users don't. A dry quote has no
/// deposit address, so nothing can ever be paid or refunded through it.
pub const FEE_QUOTE_TESTNET_REFUND_TO: &str = "wrap.near";
/// wNEAR on NEAR mainnet: the price of testnet's `wrap.testnet`.
pub const WRAP_NEAR: &str = "nep141:wrap.near";

/// Both endpoints the program calls.
pub trait Net: Info + Quoter {}
impl<T: Info + Quoter> Net for T {}

/// What a run gets from its surroundings rather than from the vault's input.
pub struct Env {
    pub now_ms: u64,
    /// Testnet only (§3.7, option A): the stand-in quote key, an OutLayer secret. When
    /// set, the program signs the rescue's quote itself instead of asking 1Click for a
    /// live one, as the testnet keeper does. The mainnet vault trusts only 1Click's key,
    /// so a stand-in quote can never pay there.
    pub stand_in_key: Option<String>,
}

/// A number as the answer carries it: a string, so the vault parses it exactly. Health
/// with no positions is infinite, which JSON can't hold, so it reads "Infinity" as
/// JavaScript prints it.
pub fn number_text(x: f64) -> String {
    if x.is_infinite() {
        if x > 0.0 { "Infinity".into() } else { "-Infinity".into() }
    } else {
        format!("{x}")
    }
}

/// The vault's `input_data` (docs/v2-design.md §3.3).
struct Input {
    user: String,
    hl_address: String,
    /// The Hyperliquid info endpoint, from the vault's init arguments.
    info_url: String,
    trigger: f64,
    target: f64,
    refund_to: String,
    /// The rescue quote's `depositType` and `refundType` (absent: ORIGIN_CHAIN).
    deposit_type: DepositType,
    /// The assets a rescue may spend, in the user's order: the input's own fields first,
    /// then `fallbacks`. Never empty.
    assets: Vec<Asset>,
}

/// One asset a rescue may spend, and its limits.
struct Asset {
    max_amount: String,
    min_amount: u128,
    origin_asset: String,
    token: String,
    /// Present when the origin asset isn't the USD asset (docs/v3-intents.md §4).
    usd: Option<UsdLimits>,
}

/// The most fallbacks an input may list.
pub const MAX_FALLBACKS: usize = 4;

/// Why an asset gave no rescue: `Dust` moves on to the next asset, `Fail` is `unknown`.
#[derive(Debug, PartialEq)]
enum Miss {
    Dust(String),
    Fail(String),
}

/// 1Click's refusals of an amount too small to quote on this route, checked live on
/// 2 December 2026: 0.001 wNEAR gave "Amount is too low for bridge, try at least …",
/// 0.1 wNEAR "Amount is too low for the destination chain", both HTTP 400.
fn too_low_to_quote(why: &str) -> bool {
    why.starts_with("HTTP 400: Amount is too low")
}

/// The dollar limits for a reserve in another asset. `max_amount` is then that asset's
/// reserve in its own base units, and these, in 6-decimal USDC, bound the rescue.
struct UsdLimits {
    /// min(per-rescue cap, what's left today).
    max: String,
    /// The smallest rescue.
    min: u128,
}

fn digits(s: &str) -> Option<u128> {
    (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse().ok()).flatten()
}

/// One asset's fields: the input's own, or one entry of `fallbacks`.
fn parse_asset(input: &Map<String, Value>) -> Result<Asset, &'static str> {
    let text = |k: &str| input.get(k).and_then(Value::as_str).map(str::to_owned);
    let max_amount = text("max_amount").filter(|m| digits(m).is_some()).ok_or("the input has no max_amount")?;
    let min_amount = text("min_amount").as_deref().and_then(digits).ok_or("the input has no min_amount")?;
    let origin_asset = text("origin_asset").ok_or("the input has no origin_asset")?;
    let token = origin_asset.strip_prefix("nep141:").filter(|t| !t.is_empty()).ok_or("the origin asset isn't a NEP-141 token")?.to_owned();
    let usd = match (input.get("max_usd"), input.get("min_usd")) {
        (None, None) => None,
        (Some(_), None) => return Err("the input has max_usd without min_usd"),
        (None, Some(_)) => return Err("the input has min_usd without max_usd"),
        (Some(max), Some(min)) => {
            let max = max.as_str().filter(|m| digits(m).is_some()).ok_or("the input's max_usd isn't a digit string")?;
            let min = min.as_str().and_then(digits).ok_or("the input's min_usd isn't a digit string")?;
            Some(UsdLimits { max: max.to_owned(), min })
        }
    };
    Ok(Asset { max_amount, min_amount, origin_asset, token, usd })
}

fn parse_input(input: &Map<String, Value>) -> Result<Input, &'static str> {
    let text = |k: &str| input.get(k).and_then(Value::as_str).map(str::to_owned);
    let hl_address = text("hl_address").ok_or("the input has no hl_address")?;
    let info_url = text("hl_api").as_deref().and_then(read::info_url).ok_or("the Hyperliquid API isn't one a vault can name")?;
    let trigger = input.get("trigger").and_then(to_number).filter(|t| *t > 0.0).ok_or("the input has no positive trigger")?;
    let user = text("user").ok_or("the input has no user")?;
    let target = input.get("target").and_then(to_number).filter(|t| *t > trigger).ok_or("the input has no target above the trigger")?;
    let mut assets = vec![parse_asset(input)?];
    if text("destination_asset").as_deref() != Some(stand_in::DESTINATION_ASSET) {
        return Err("the destination asset isn't Hyperliquid perps USDC");
    }
    let refund_to = text("refund_to").ok_or("the input has no refund_to")?;
    if refund_to != user {
        return Err("a failed swap must refund the user's own account");
    }
    let deposit_type = match input.get("deposit_type") {
        None => DepositType::OriginChain,
        Some(v) => v.as_str().and_then(DepositType::parse).ok_or("the input's deposit_type isn't INTENTS or ORIGIN_CHAIN")?,
    };
    if let Some(fallbacks) = input.get("fallbacks") {
        let list = fallbacks.as_array().filter(|l| l.len() <= MAX_FALLBACKS).ok_or("the input's fallbacks aren't a list of at most 4 assets")?;
        for entry in list {
            let fields = entry.as_object().ok_or("a fallback isn't an object")?;
            let asset = parse_asset(fields).map_err(|_| "a fallback's fields aren't valid")?;
            if assets.iter().any(|a| a.origin_asset == asset.origin_asset) {
                return Err("an asset is listed twice");
            }
            assets.push(asset);
        }
    }
    Ok(Input { user, hl_address, info_url, trigger, target, refund_to, deposit_type, assets })
}

/// The mainnet asset whose 1Click price stands for `origin_asset`. 1Click lists only
/// mainnet tokens, so in testnet mode the testnet tokens a v3 vault holds are priced by
/// their mainnet twins; in mainnet mode an asset is its own.
pub fn price_twin(origin_asset: &str, testnet: bool) -> Option<&str> {
    if !testnet {
        return Some(origin_asset);
    }
    match origin_asset {
        "nep141:usdc.lifeline-team.testnet" => Some(FEE_QUOTE_ASSET),
        "nep141:wrap.testnet" => Some(WRAP_NEAR),
        _ => None,
    }
}

/// The answer's numbers, from the reading its decision rests on.
fn put_reading(out: &mut Map<String, Value>, s: &Snapshot) {
    out.insert("observed_at_ms".into(), json!(s.time_ms as u64));
    out.insert("account_value".into(), json!(number_text(s.account_value)));
    out.insert("maintenance_margin".into(), json!(number_text(s.maintenance_margin_used)));
    out.insert("health".into(), json!(number_text(s.health)));
}

fn finish(mut out: Map<String, Value>, decision: &str, reason: &str) -> Value {
    out.insert("decision".into(), json!(decision));
    out.insert("reason".into(), json!(reason));
    Value::Object(out)
}

fn unknown_from(base: Map<String, Value>, why: &Unknown) -> Value {
    match why {
        Unknown::ApiError(detail) => finish(base, "unknown", &format!("API_ERROR: {detail}")),
        other => finish(base, "unknown", other.code()),
    }
}

/// A deposit address for a stand-in quote: 64 hex characters, like 1Click's implicit
/// accounts, and different for every user, reading and amount. The vault refuses any
/// address it has paid before, so a repeat can't pay twice.
pub fn stand_in_deposit_address(user: &str, observed_at_ms: u64, amount: u128) -> String {
    let digest = Sha256::digest(format!("lifeline stand-in deposit\n{user}\n{observed_at_ms}\n{amount}").as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// A 1Click ask for this user: their Hyperliquid address, refunding their own account.
fn ask<'a>(input: &'a Input, asset: &'a Asset, amount: &'a str, dry: bool, now_ms: u64) -> Ask<'a> {
    Ask { amount, recipient: &input.hl_address, refund_to: &input.refund_to, origin_asset: &asset.origin_asset, dry, now_ms }
}

/// The rescue's size for this reading and fee, inside the vault's limits.
fn sized(input: &Input, asset: &Asset, s: &Snapshot, withdraw_fee_usd: f64) -> Result<u128, &'static str> {
    // max_amount is already min(per-rescue cap, what's left today, reserve).
    sized_within(input, s, withdraw_fee_usd, &asset.max_amount, asset.min_amount)
}

/// The rescue's size in USDC base units, at most `max` and at least `min`.
fn sized_within(input: &Input, s: &Snapshot, withdraw_fee_usd: f64, max: &str, min: u128) -> Result<u128, &'static str> {
    let size = size_rescue(&SizingInput {
        account_value: s.account_value,
        maintenance_margin_used: s.maintenance_margin_used,
        policy: SizingPolicy { target: input.target, max_per_rescue: max, max_per_day: max },
        withdraw_fee_usd,
        reserve: max,
        spent_today: 0,
    })
    .ok_or("the rescue size can't be computed")?;
    if size.amount < min || size.amount > digits(max).unwrap_or(0) {
        return Err("the vault's limits leave less than the smallest rescue");
    }
    Ok(size.amount)
}

/// A rescue in an asset that isn't USDC (docs/v3-intents.md §4): sized in dollars within
/// `usd`, priced by one dry 1Click quote (`dry`: the whole reserve, `max_amount`, of the
/// asset's mainnet twin), and turned into that asset's base units: ceil(usd × 100 /
/// price), at most the reserve. Returns the amount to send and what it is worth at that
/// price, for the stand-in quote.
fn priced_rescue(net: &mut dyn Net, input: &Input, asset: &Asset, usd: &UsdLimits, s: &Snapshot, dry: &Ask, one_click: &VerifyingKey) -> Result<(u128, stand_in::Priced), Miss> {
    let fail = |why: &str| Miss::Fail(why.to_owned());
    let dust = |why: &str| Miss::Dust(why.to_owned());
    // A first size without the fee, so limits too small fail before any quote.
    sized_within(input, s, 0.0, &usd.max, usd.min).map_err(fail)?;
    let reserve = digits(&asset.max_amount).filter(|r| *r > 0).ok_or_else(|| dust("the reserve is empty"))?;
    // The pricing quote has the rescue's deposit type: 1Click refuses an ORIGIN_CHAIN quote for
    // a token whose refund account isn't registered with it (wNEAR refunding wrap.near).
    let probe = get_quote_as(net, dry, one_click, input.deposit_type).map_err(|why| {
        let miss = if too_low_to_quote(&why) { Miss::Dust } else { Miss::Fail };
        miss(format!("the dry quote was refused: {why}"))
    })?;
    let fee = digits(&probe.withdraw_fee).ok_or_else(|| fail("the dry quote's fee can't be read"))?;
    let out = digits(&probe.amount_out).ok_or_else(|| fail("the dry quote's price can't be read"))?;
    // 8-decimal Hyperliquid USDC per base unit of the asset, before 1Click's flat fee.
    let price = out.saturating_add(fee) as f64 / reserve as f64;
    if !(price.is_finite() && price > 0.0) {
        return Err(fail("the dry quote's price can't be read"));
    }
    let dollars = sized_within(input, s, fee as f64 / HYPERLIQUID_UNITS, &usd.max, usd.min).map_err(fail)?;
    // The tiny margin keeps float error in `worth` from flooring the value one unit under
    // `dollars` (and so under `min_usd`, when the size sits on that floor).
    let wanted = (dollars as f64 * 100.0 / price * (1.0 + 1e-12)).ceil();
    if !(wanted.is_finite() && wanted >= 1.0) {
        return Err(fail("the rescue is less than one base unit of this asset"));
    }
    let mut amount = (wanted as u128).min(reserve);
    let worth = |amount: u128| (amount as f64 * price).floor() as u128;
    // Rounding up to whole base units must not push the value over the dollar cap.
    if worth(amount) / 100 > digits(&usd.max).unwrap_or(0) {
        amount -= 1;
    }
    if amount == 0 || worth(amount) / 100 < usd.min {
        // Dust only when the whole reserve is worth less; otherwise rounding to whole base units
        // left no amount between the floor and the cap, which another asset can't fix.
        let why = "the reserve is worth less than the smallest rescue";
        return Err(if amount == reserve { dust(why) } else { fail(why) });
    }
    let (Ok(worth), Ok(fee)) = (i128::try_from(worth(amount)), i128::try_from(fee)) else { return Err(fail("the dry quote's price can't be read")) };
    if worth <= fee {
        return Err(dust("the rescue is worth less than 1Click's fee"));
    }
    Ok((amount, stand_in::Priced { amount_out: worth - fee, withdraw_fee: fee }))
}

/// One asset's rescue size, and for an asset priced in dollars its price, or why it has none.
#[allow(clippy::too_many_arguments)]
fn size_asset(net: &mut dyn Net, input: &Input, asset: &Asset, twin: Option<&str>, s: &Snapshot, env: &Env, fee_refund_to: &str, one_click: &VerifyingKey) -> Result<(u128, Option<stand_in::Priced>), Miss> {
    match (&asset.usd, twin) {
        // Another asset: one dry quote for its whole reserve gives its price and the fee.
        (Some(usd), Some(twin)) => {
            let dry = Ask { amount: &asset.max_amount, recipient: &input.hl_address, refund_to: fee_refund_to, origin_asset: twin, dry: true, now_ms: env.now_ms };
            priced_rescue(net, input, asset, usd, s, &dry, one_click).map(|(amount, priced)| (amount, Some(priced)))
        }
        _ => {
            let fail = |why: &str| Miss::Fail(why.to_owned());
            let draft = sized(input, asset, s, 0.0).map_err(fail)?;
            let draft_text = draft.to_string();
            let fee_ask = Ask { amount: &draft_text, recipient: &input.hl_address, refund_to: fee_refund_to, origin_asset: FEE_QUOTE_ASSET, dry: true, now_ms: env.now_ms };
            let probe = get_quote(net, &fee_ask, one_click).map_err(|why| Miss::Fail(format!("the dry quote was refused: {why}")))?;
            let fee = to_number(&json!(probe.withdraw_fee)).ok_or_else(|| fail("the dry quote's fee can't be read"))?;
            sized(input, asset, s, fee / HYPERLIQUID_UNITS).map(|amount| (amount, None)).map_err(fail)
        }
    }
}

/// The program's answer to one run (docs/v2-design.md §3.5). Every 1Click quote is
/// checked against 1Click's own key.
pub fn answer(stdin: &str, net: &mut dyn Net, env: &Env) -> Value {
    let one_click = signed::public_key(signed::ONE_CLICK_QUOTE_SIGNER).expect("1Click's key is valid");
    run(stdin, net, env, &one_click)
}

/// `answer`, with the key 1Click's quotes are checked against as an argument, so unit
/// tests can feed quotes signed with a throwaway key (1Click's own can't sign new ones).
fn run(stdin: &str, net: &mut dyn Net, env: &Env, one_click: &VerifyingKey) -> Value {
    let mut base = Map::new();
    base.insert("v".into(), json!(ANSWER_VERSION));
    let raw = match serde_json::from_str::<Value>(stdin) {
        Ok(Value::Object(raw)) => raw,
        Ok(_) => return finish(base, "unknown", "the input is not a JSON object"),
        Err(_) => return finish(base, "unknown", "the input is not JSON"),
    };
    if let Some(user) = raw.get("user").and_then(Value::as_str) {
        base.insert("user".into(), json!(user));
    }
    if let Some(address) = raw.get("hl_address").and_then(Value::as_str) {
        base.insert("hl_address".into(), json!(address));
    }
    let input = match parse_input(&raw) {
        Ok(input) => input,
        Err(why) => return finish(base, "unknown", why),
    };

    // A live 1Click quote pays Hyperliquid mainnet, so mainnet mode reads mainnet only.
    if env.stand_in_key.is_none() && input.info_url != format!("{}/info", read::HL_MAINNET) {
        return finish(base, "unknown", "a live 1Click quote pays Hyperliquid mainnet, not the API this vault names");
    }
    // An asset priced in dollars needs a mainnet price: for the first asset, known before any
    // request; a fallback without one fails only if the run reaches it.
    const NO_TWIN: &str = "no mainnet price for this testnet asset";
    let twins: Vec<Option<Option<String>>> = input
        .assets
        .iter()
        .map(|asset| asset.usd.as_ref().map(|_| price_twin(&asset.origin_asset, env.stand_in_key.is_some()).map(str::to_owned)))
        .collect();
    if matches!(twins.first(), Some(Some(None))) {
        return finish(base, "unknown", NO_TWIN);
    }

    // Requests 1 and 2.
    let first = match read_account(net, &input.info_url, &input.hl_address) {
        Ok((snapshot, _mode)) => snapshot,
        Err(why) => return unknown_from(base, &why),
    };
    let mut out = base.clone();
    put_reading(&mut out, &first);
    if first.health >= input.trigger {
        return finish(out, "none", "at or above the trigger");
    }

    // Request 4: a dry quote for 1Click's fee, on a first size without it. It prices
    // mainnet USDC, and in testnet mode refunds a mainnet account (see the constants).
    // The USDC fee quote stays ORIGIN_CHAIN (the price and fee are the same, docs/v3-intents.md
    // §2, and nothing is paid through it); another asset's pricing quote takes the rescue's type.
    let fee_refund_to = if env.stand_in_key.is_some() { FEE_QUOTE_TESTNET_REFUND_TO } else { input.refund_to.as_str() };
    // The first asset in the user's order that isn't dust; any other miss is unknown.
    let mut skipped: Vec<(&str, String)> = vec![];
    let mut chosen = None;
    for (asset, twin) in input.assets.iter().zip(&twins) {
        let twin = match twin {
            Some(None) => return finish(out, "unknown", NO_TWIN),
            Some(Some(twin)) => Some(twin.as_str()),
            None => None,
        };
        match size_asset(net, &input, asset, twin, &first, env, fee_refund_to, one_click) {
            Ok((amount, priced)) => {
                chosen = Some((asset, amount, priced));
                break;
            }
            Err(Miss::Dust(why)) => skipped.push((&asset.origin_asset, why)),
            Err(Miss::Fail(why)) => return finish(out, "unknown", &why),
        }
    }
    let Some((asset, amount, priced)) = chosen else {
        let reason = match skipped.as_slice() {
            [(_, why)] => why.clone(),
            all => format!("every asset is too small for a rescue: {}", all.iter().map(|(a, why)| format!("{a}: {why}")).collect::<Vec<_>>().join("; ")),
        };
        return finish(out, "unknown", &reason);
    };
    let amount_text = amount.to_string();

    // Request 5, or on testnet a stand-in quote: the deposit address and signed text.
    let (deposit_address, quote_id, quote, signature) = match &env.stand_in_key {
        Some(key) => {
            let deposit = stand_in_deposit_address(&input.user, first.time_ms as u64, amount);
            let q = stand_in::StandIn { user: &input.user, token: &asset.token, amount: &amount_text, recipient: &input.hl_address, deposit_address: &deposit, now_ms: env.now_ms, refund_to: Some(&input.refund_to), timestamp_ms: None };
            match stand_in::sign_quote_priced(&q, input.deposit_type, priced, key) {
                Ok((text, signature)) => (deposit.clone(), format!("stand-in-{}", &deposit[..16]), text, signature),
                Err(why) => return finish(out, "unknown", &format!("the stand-in quote can't be signed: {why}")),
            }
        }
        None => match get_quote_as(net, &ask(&input, asset, &amount_text, false, env.now_ms), one_click, input.deposit_type) {
            Ok(q) => match (q.deposit_address, q.signed) {
                (Some(deposit), Some(signed)) => (deposit, q.quote_id, signed.text, signed.signature),
                _ => return finish(out, "unknown", "the live quote has no deposit address"),
            },
            Err(why) => return finish(out, "unknown", &format!("the live quote was refused: {why}")),
        },
    };

    // Request 3: still under the trigger with the quote in hand?
    let latest = match read_health(net, &input.info_url, &input.hl_address) {
        Ok(s) => s,
        Err(why) => return unknown_from(base, &why),
    };
    let mut out = base.clone();
    put_reading(&mut out, &latest);
    if latest.health >= input.trigger {
        return finish(out, "none", "recovered above the trigger on the second read");
    }
    out.insert(
        "rescue".into(),
        json!({
            "token": asset.token, "amount": amount_text, "deposit_address": deposit_address,
            "recipient": input.hl_address, "quote_id": quote_id, "quote": quote, "signature": signature,
        }),
    );
    // The assets passed over as dust, so a reader sees why the rescue isn't in the first.
    if !skipped.is_empty() {
        out.insert("skipped".into(), json!(skipped.iter().map(|(a, _)| *a).collect::<Vec<_>>()));
    }
    bounded(finish(out, "rescue", "under the trigger on both reads"))
}

/// An answer the poke's deposit can't carry (over MAX_ANSWER_BYTES) becomes unknown,
/// without the rescue, rather than a run that fails.
pub fn bounded(answer: Value) -> Value {
    if answer.to_string().len() <= MAX_ANSWER_BYTES {
        return answer;
    }
    let Value::Object(mut out) = answer else { return answer };
    // The list of skipped assets is only an explanation: it goes first, never the rescue.
    if out.remove("skipped").is_some() && Value::Object(out.clone()).to_string().len() <= MAX_ANSWER_BYTES {
        return Value::Object(out);
    }
    out.remove("rescue");
    finish(out, "unknown", "the answer would be over 2048 bytes")
}

/// What the program reads with outside a wasm32-wasip2 build: nothing. Every request
/// fails, so a native run answers unknown.
pub struct NoNetwork;

impl Info for NoNetwork {
    fn post(&mut self, _url: &str, _body: &Value) -> Result<Value, String> {
        Err("no network outside the wasm32-wasip2 build".into())
    }
}

impl Quoter for NoNetwork {
    fn quote(&mut self, _body: &Value) -> Result<Value, String> {
        Err("no network outside the wasm32-wasip2 build".into())
    }
}

#[cfg(test)]
mod tests_v3;

#[cfg(test)]
mod tests {
    use super::*;

    const ENV: Env = Env { now_ms: 0, stand_in_key: None };

    #[test]
    fn answers_unknown_never_rescue_for_bad_input() {
        let hl = "0x1111111111111111111111111111111111111111";
        let full = |change: &dyn Fn(&mut Value)| {
            let mut v = json!({ "v": 1, "user": "alice.testnet", "hl_address": hl, "hl_api": read::HL_MAINNET, "trigger": "1.5", "target": "2", "max_amount": "3000000", "min_amount": "2000000",
                "origin_asset": "nep141:usdc.testnet", "destination_asset": stand_in::DESTINATION_ASSET, "refund_to": "alice.testnet" });
            change(&mut v);
            v.to_string()
        };
        for (input, reason) in [
            ("".to_owned(), "the input is not JSON"),
            ("[1,2]".to_owned(), "the input is not a JSON object"),
            (full(&|v| { v.as_object_mut().unwrap().remove("hl_address"); }), "the input has no hl_address"),
            (full(&|v| v["trigger"] = json!("0")), "the input has no positive trigger"),
            (full(&|v| { v.as_object_mut().unwrap().remove("hl_api"); }), "the Hyperliquid API isn't one a vault can name"),
            (full(&|v| v["hl_api"] = json!("https://evil.example")), "the Hyperliquid API isn't one a vault can name"),
            (full(&|v| v["hl_api"] = json!("https://api.hyperliquid.xyz/")), "the Hyperliquid API isn't one a vault can name"),
            (full(&|v| v["hl_api"] = json!("http://api.hyperliquid.xyz")), "the Hyperliquid API isn't one a vault can name"),
            (full(&|v| v["target"] = json!("1.4")), "the input has no target above the trigger"),
            (full(&|v| v["max_amount"] = json!("3 USDC")), "the input has no max_amount"),
            (full(&|v| v["origin_asset"] = json!("usdc.testnet")), "the origin asset isn't a NEP-141 token"),
            (full(&|v| v["destination_asset"] = json!("1cs_v1:hypercore:erc20:0x6d1e7cde53ba9467b783cb7c530ce054")), "the destination asset isn't Hyperliquid perps USDC"),
            (full(&|v| v["refund_to"] = json!("mallory.testnet")), "a failed swap must refund the user's own account"),
        ] {
            let out = answer(&input, &mut NoNetwork, &ENV);
            assert_eq!(out["v"], 1, "{input:?}");
            assert_eq!(out["decision"], "unknown", "{input:?}");
            assert_eq!(out["reason"], reason, "{input:?}");
        }
    }

    #[test]
    fn numbers_print_as_javascript_prints_them() {
        assert_eq!(number_text(1.5), "1.5");
        assert_eq!(number_text(2.0), "2");
        assert_eq!(number_text(12345.678901), "12345.678901");
        assert_eq!(number_text(0.1 + 0.2), "0.30000000000000004");
        assert_eq!(number_text(f64::INFINITY), "Infinity");
    }

    #[test]
    fn an_answer_over_2048_bytes_loses_its_rescue_and_is_unknown() {
        let small = json!({ "v": 1, "decision": "rescue", "rescue": { "quote": "x" } });
        assert_eq!(bounded(small.clone()), small);
        let big = json!({ "v": 1, "health": "1.2", "decision": "rescue", "reason": "r", "rescue": { "quote": "x".repeat(MAX_ANSWER_BYTES) } });
        let out = bounded(big);
        assert_eq!(out, json!({ "v": 1, "health": "1.2", "decision": "unknown", "reason": "the answer would be over 2048 bytes" }));
    }

    #[test]
    fn stand_in_deposit_addresses_look_like_one_clicks_and_differ() {
        let a = stand_in_deposit_address("alice.testnet", 1, 2_000_000);
        assert_eq!(a.len(), 64);
        assert!(a.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        assert_ne!(a, stand_in_deposit_address("alice.testnet", 2, 2_000_000));
        assert_ne!(a, stand_in_deposit_address("bob.testnet", 1, 2_000_000));
        assert_ne!(a, stand_in_deposit_address("alice.testnet", 1, 2_000_001));
    }
}
