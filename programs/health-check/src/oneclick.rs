//! Step A5: 1Click quotes, NEAR USDC to Hyperliquid perps USDC (docs/v2-design.md §2,
//! requests 4 and 5). A port of `getQuote` and its checks in packages/intents/src/oneclick.ts:
//! the same request body, and every field the program sent must come back unchanged
//! before any field of the answer is read. The recipient, the refund account and both
//! assets are named in the refusal, since those are where money would go.
//!
//! 1Click's signature is checked first, as `parseQuote` checks it, so no field of a quote
//! someone changed is ever read. The vault checks the same signature again on chain.

use crate::signed::verified;
use crate::stand_in::{DESTINATION_ASSET, SLIPPAGE_BPS};
use ed25519_dalek::VerifyingKey;
use serde_json::{json, Value};

/// 1Click's quote endpoint, fixed, never taken from the input.
pub const QUOTE_URL: &str = "https://1click.chaindefuser.com/v0/quote";
/// How far ahead the request asks 1Click to honour a deposit, as the keeper asks.
pub const DEADLINE_MS: u64 = 5 * 60 * 1000;

/// One POST to 1Click's quote endpoint: the parsed JSON body, or why there is none.
pub trait Quoter {
    fn quote(&mut self, body: &Value) -> Result<Value, String>;
}

/// What the program asks 1Click for.
pub struct Ask<'a> {
    /// USDC base units sent from NEAR, as a decimal string.
    pub amount: &'a str,
    /// The user's Hyperliquid address: the only place the money may go.
    pub recipient: &'a str,
    /// The user's NEAR account: where a failed swap must refund.
    pub refund_to: &'a str,
    /// `nep141:<USDC contract>`.
    pub origin_asset: &'a str,
    pub dry: bool,
    pub now_ms: u64,
}

/// Where the deposit comes from and where a failed swap refunds: both on the origin
/// chain (a NEP-141 transfer, v1 and v2-beta), or both inside NEAR Intents (v3,
/// docs/v3-intents.md §2). A quote's `depositType` and `refundType` are always the same.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DepositType {
    #[default]
    OriginChain,
    Intents,
}

impl DepositType {
    /// The value 1Click's `depositType` and `refundType` take.
    pub fn as_str(self) -> &'static str {
        match self {
            DepositType::OriginChain => "ORIGIN_CHAIN",
            DepositType::Intents => "INTENTS",
        }
    }

    /// The input's `deposit_type`: exactly one of the two names.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "ORIGIN_CHAIN" => Some(DepositType::OriginChain),
            "INTENTS" => Some(DepositType::Intents),
            _ => None,
        }
    }
}

/// The request body, field for field as packages/intents sends it.
pub fn request(ask: &Ask) -> Value {
    request_as(ask, DepositType::OriginChain)
}

/// `request` with `depositType` and `refundType` both `deposit_type`. `refundTo` is the
/// ask's either way: with INTENTS a failed swap refunds that account's intents balance.
pub fn request_as(ask: &Ask, deposit_type: DepositType) -> Value {
    json!({
        "dry": ask.dry,
        "swapType": "EXACT_INPUT",
        "slippageTolerance": SLIPPAGE_BPS,
        "originAsset": ask.origin_asset,
        "depositType": deposit_type.as_str(),
        "destinationAsset": DESTINATION_ASSET,
        "amount": ask.amount,
        "refundTo": ask.refund_to,
        "refundType": deposit_type.as_str(),
        "recipient": ask.recipient,
        "recipientType": "DESTINATION_CHAIN",
        "deadline": crate::stand_in::iso_time(ask.now_ms + DEADLINE_MS),
    })
}

/// A quote whose echoed request matched what was sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quote {
    /// `correlationId`: the vault's `quote_id`.
    pub quote_id: String,
    /// Only on a live (not dry) quote.
    pub deposit_address: Option<String>,
    pub amount_in: String,
    pub amount_out: String,
    pub min_amount_out: String,
    /// 1Click's flat fee, in 8-decimal Hyperliquid USDC: what the rescue size adds.
    pub withdraw_fee: String,
    pub quoted_at: String,
    /// On a live quote: the text 1Click signed and its signature, for the vault.
    pub signed: Option<Signed>,
}

/// The text 1Click signed, as the vault's `rescue` takes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signed {
    pub text: String,
    pub signature: String,
}

/// The fields whose change would send money somewhere else, checked by name first.
const WHERE_MONEY_GOES: [(&str, &str); 4] =
    [("recipient", "recipient"), ("refundTo", "refund account"), ("originAsset", "origin asset"), ("destinationAsset", "destination asset")];

/// Refuses a quote `signer` didn't sign or that doesn't answer exactly what was asked,
/// then reads it.
pub fn check(raw: &Value, sent: &Value, signer: &VerifyingKey) -> Result<Quote, String> {
    let (signed_text, signature) = verified(raw, signer).ok_or("the quote's signature is invalid")?;
    let echoed = raw.get("quoteRequest").and_then(Value::as_object).ok_or("the quote has no quoteRequest")?;
    let sent = sent.as_object().ok_or("the request isn't an object")?;
    for (field, name) in WHERE_MONEY_GOES {
        if echoed.get(field) != sent.get(field) {
            return Err(format!("the quote's {name} isn't the one asked for"));
        }
    }
    // Every other field too, except the deadline: 1Click sets its own, and a stale quote
    // fails the vault's age check anyway.
    for (field, value) in sent {
        if field != "deadline" && echoed.get(field) != Some(value) {
            return Err(format!("the quote doesn't answer what was asked: {field} differs"));
        }
    }

    let quote = raw.get("quote").ok_or("the quote is missing a field")?;
    let text = |v: Option<&Value>| v.and_then(Value::as_str).map(str::to_owned);
    let field = |name: &str| text(quote.get(name)).ok_or_else(|| "the quote is missing a field".to_owned());
    let dry = sent.get("dry") == Some(&Value::Bool(true));
    let deposit_address = text(quote.get("depositAddress"));
    if !dry && deposit_address.is_none() {
        return Err("a live quote has no deposit address".into());
    }
    Ok(Quote {
        quote_id: text(raw.get("correlationId")).ok_or("the quote is missing a field")?,
        quoted_at: text(raw.get("timestamp")).ok_or("the quote is missing a field")?,
        deposit_address: if dry { None } else { deposit_address },
        amount_in: field("amountIn")?,
        amount_out: field("amountOut")?,
        min_amount_out: field("minAmountOut")?,
        withdraw_fee: field("withdrawFee")?,
        signed: if dry { None } else { Some(Signed { text: signed_text, signature }) },
    })
}

/// Asks 1Click and checks the answer against `signer`, 1Click's key.
pub fn get_quote(quoter: &mut dyn Quoter, ask: &Ask, signer: &VerifyingKey) -> Result<Quote, String> {
    get_quote_as(quoter, ask, signer, DepositType::OriginChain)
}

/// `get_quote` with `depositType` and `refundType` both `deposit_type`.
pub fn get_quote_as(quoter: &mut dyn Quoter, ask: &Ask, signer: &VerifyingKey, deposit_type: DepositType) -> Result<Quote, String> {
    let sent = request_as(ask, deposit_type);
    let raw = quoter.quote(&sent)?;
    check(&raw, &sent, signer)
}
