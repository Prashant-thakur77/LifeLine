//! Step A6: the exact text 1Click signs, and its signature. A port of `signedQuotePayload`
//! in packages/intents/src/signed.ts: the request and quote fields 1Click covers, plus
//! the timestamp, as JSON with sorted keys. The vault gets this text with the signature,
//! checks the signature on chain, and reads where the money goes from it.
//!
//! JavaScript rules this keeps:
//! - a value that is `undefined` is left out, and `null` is kept;
//! - the fields wrapped in `present()` are also left out when JavaScript reads them as
//!   false: `0`, `""`, `false` and `null` (the string `"0"` is kept);
//! - on a live quote the quote's `deadline` replaces the request's, even when it is
//!   missing, so then neither is in the text.

use ed25519_dalek::{Signature, VerifyingKey};
use serde_json::{Map, Value};

/// 1Click's quote-signing key, `ONE_CLICK_QUOTE_SIGNER` in packages/intents.
pub const ONE_CLICK_QUOTE_SIGNER: &str = "ed25519:reYaWhvwu8Jzo3WUM3zhn6VrhuMEF4eADL17qtRVifc";

const REQUEST_FIELDS: [&str; 12] =
    ["dry", "swapType", "slippageTolerance", "originAsset", "depositType", "destinationAsset", "amount", "refundTo", "refundType", "recipient", "recipientType", "deadline"];
const REQUEST_PRESENT: [&str; 5] = ["quoteWaitingTimeMs", "referral", "virtualChainRecipient", "virtualChainRefundRecipient", "customRecipientMsg"];
const AMOUNTS: [&str; 8] = ["amountIn", "amountInFormatted", "amountInUsd", "minAmountIn", "amountOut", "amountOutFormatted", "amountOutUsd", "minAmountOut"];
const LIVE_PRESENT: [&str; 7] = ["depositAddress", "depositMemo", "deadline", "timeWhenInactive", "timeEstimate", "refundFee", "withdrawFee"];

/// JavaScript's truthiness, for `present()`.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// `{ ...object, [name]: value }` where a missing value is `undefined`: it removes the key.
fn put(out: &mut Map<String, Value>, name: &str, value: Option<&Value>) {
    match value {
        Some(v) => {
            out.insert(name.to_owned(), v.clone());
        }
        None => {
            out.remove(name);
        }
    }
}

/// The text 1Click signed for this quote response. serde_json's map keeps keys sorted, as
/// `json-stable-stringify` sorts them.
pub fn signed_payload(raw: &Value) -> String {
    let empty = Map::new();
    let request = raw.get("quoteRequest").and_then(Value::as_object).unwrap_or(&empty);
    let quote = raw.get("quote").and_then(Value::as_object).unwrap_or(&empty);
    let mut out = Map::new();
    for name in REQUEST_FIELDS {
        put(&mut out, name, request.get(name));
    }
    for name in REQUEST_PRESENT {
        put(&mut out, name, request.get(name).filter(|v| truthy(v)));
    }
    for name in AMOUNTS {
        put(&mut out, name, quote.get(name));
    }
    if request.get("dry").is_some_and(truthy) {
        // A dry quote signs only the amounts.
    } else {
        for name in LIVE_PRESENT {
            put(&mut out, name, quote.get(name).filter(|v| truthy(v)));
        }
    }
    put(&mut out, "timestamp", raw.get("timestamp"));
    Value::Object(out).to_string()
}

/// The 32-byte public key in a NEAR `ed25519:<base58>` public key.
pub fn public_key(key: &str) -> Result<VerifyingKey, String> {
    let bytes = bs58::decode(key.strip_prefix("ed25519:").unwrap_or(key)).into_vec().map_err(|_| "the key isn't base58".to_owned())?;
    let bytes: [u8; 32] = bytes.as_slice().try_into().map_err(|_| "the key isn't 32 bytes".to_owned())?;
    VerifyingKey::from_bytes(&bytes).map_err(|_| "the key isn't a valid ed25519 point".to_owned())
}

/// Whether `signature` (`ed25519:<base58>`) is `signer`'s over the base58 SHA-256 of
/// `payload`, the message 1Click signs. Strict verification: never looser than the vault.
pub fn is_signed(payload: &str, signature: &str, signer: &VerifyingKey) -> bool {
    let Some(raw) = signature.strip_prefix("ed25519:").and_then(|s| bs58::decode(s).into_vec().ok()) else { return false };
    let Ok(signature) = Signature::from_slice(&raw) else { return false };
    signer.verify_strict(crate::stand_in::signed_hash(payload).as_bytes(), &signature).is_ok()
}

/// A quote response's signed text, if `signer` signed it.
pub fn verified(raw: &Value, signer: &VerifyingKey) -> Option<(String, String)> {
    let signature = raw.get("signature")?.as_str()?;
    let payload = signed_payload(raw);
    is_signed(&payload, signature, signer).then(|| (payload, signature.to_owned()))
}
