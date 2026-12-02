//! Testnet only (docs/v2-design.md §3.7, option A): a port of `signTestnetQuote` and
//! `signStandIn` in apps/keeper/src/stand-in-quote.ts. 1Click has no testnet, so the
//! testnet vault trusts a team key in 1Click's place. In the program that key will be an
//! OutLayer secret. tests/stand_in.rs holds this port to the TypeScript's exact bytes and
//! signatures (fixtures/stand-in-quote.json, generated from the TypeScript itself).

pub use crate::oneclick::DepositType;
use ed25519_dalek::{Signer, SigningKey};
use sha2::{Digest, Sha256};

/// Hyperliquid perps USDC, `ASSETS.HYPERLIQUID_USDC.assetId` in packages/shared.
pub const DESTINATION_ASSET: &str = "1cs_v1:hypercore:hip1:0x6d1e7cde53ba9467b783cb7c530ce054";
/// `MAX_QUOTE_SLIPPAGE_BPS` in packages/shared.
pub const SLIPPAGE_BPS: u32 = 100;
/// 1Click's flat fee on this route, in 8-decimal Hyperliquid USDC, as the TypeScript prices it.
const WITHDRAW_FEE: i128 = 31_530_000;

/// What a stand-in quote says. `refund_to` and `timestamp_ms` default to an honest
/// quote's: the user, and two seconds before `now_ms`.
pub struct StandIn<'a> {
    pub user: &'a str,
    pub token: &'a str,
    /// USDC base units (6 decimals), as a decimal string.
    pub amount: &'a str,
    pub recipient: &'a str,
    pub deposit_address: &'a str,
    pub now_ms: u64,
    pub refund_to: Option<&'a str>,
    pub timestamp_ms: Option<u64>,
}

/// `Date.prototype.toISOString` for a time in milliseconds since the epoch (years 0–9999).
pub fn iso_time(ms: u64) -> String {
    let days = (ms / 86_400_000) as i64;
    let rest = ms % 86_400_000;
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z", rest / 3_600_000, rest / 60_000 % 60, rest / 1000 % 60, rest % 1000)
}

fn text(s: &str) -> String {
    serde_json::to_string(s).expect("a string always serialises")
}

/// The quote text, field for field and in the TypeScript's order (`JSON.stringify` keeps
/// insertion order, so this isn't sorted). Priced as 1Click prices it: the 8-decimal
/// value, less the flat fee and 1 bp, with a 1% slippage floor.
pub fn payload(q: &StandIn) -> Result<String, String> {
    payload_priced(q, DepositType::OriginChain, None)
}

/// A stand-in quote's price, for an origin asset that isn't USDC (docs/v3-intents.md §4):
/// what `amountIn` is worth at 1Click's dry-quote price, in 8-decimal Hyperliquid USDC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Priced {
    /// `floor(amountIn × price) − withdraw_fee`.
    pub amount_out: i128,
    /// The dry quote's `withdrawFee`.
    pub withdraw_fee: i128,
}

/// `payload`, with `depositType` and `refundType` both `deposit_type`, and with `priced`
/// its amounts instead of USDC's: `amountOut` as given, the dry quote's fee, and a floor
/// 1% under `amountOut`. With `OriginChain` and no price it is exactly `payload`.
pub fn payload_priced(q: &StandIn, deposit_type: DepositType, priced: Option<Priced>) -> Result<String, String> {
    if q.amount.is_empty() || !q.amount.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("the amount isn't a whole number of base units: {:?}", q.amount));
    }
    let amount: i128 = q.amount.parse().map_err(|_| "the amount is too large".to_owned())?;
    let (out, min, fee) = match priced {
        None => {
            let out = amount * 100 - WITHDRAW_FEE - amount / 100;
            (out, out - amount, WITHDRAW_FEE)
        }
        Some(p) if p.amount_out > 0 && p.withdraw_fee >= 0 => (p.amount_out, p.amount_out - p.amount_out / 100, p.withdraw_fee),
        Some(_) => return Err("the priced amount out isn't positive".into()),
    };
    let timestamp = q.timestamp_ms.unwrap_or(q.now_ms.saturating_sub(2_000));
    Ok(format!(
        concat!(
            "{{\"amount\":{amount},\"amountIn\":{amount},\"amountOut\":{out},\"minAmountOut\":{min},",
            "\"withdrawFee\":{fee},\"depositAddress\":{deposit},\"depositType\":{deposit_type},",
            "\"destinationAsset\":{destination},\"dry\":false,\"originAsset\":{origin},",
            "\"recipient\":{recipient},\"recipientType\":\"DESTINATION_CHAIN\",\"refundTo\":{refund},",
            "\"refundType\":{deposit_type},\"slippageTolerance\":{slippage},\"swapType\":\"EXACT_INPUT\",",
            "\"timestamp\":{timestamp}}}"
        ),
        amount = text(q.amount),
        out = text(&out.to_string()),
        min = text(&min.to_string()),
        fee = text(&fee.to_string()),
        deposit_type = text(deposit_type.as_str()),
        deposit = text(q.deposit_address),
        destination = text(DESTINATION_ASSET),
        origin = text(&format!("nep141:{}", q.token)),
        recipient = text(q.recipient),
        refund = text(q.refund_to.unwrap_or(q.user)),
        slippage = SLIPPAGE_BPS,
        timestamp = text(&iso_time(timestamp)),
    ))
}

/// The message 1Click signs: the base58 text of the payload's SHA-256.
pub fn signed_hash(payload: &str) -> String {
    bs58::encode(Sha256::digest(payload.as_bytes())).into_string()
}

/// The signature 1Click would give these exact bytes, made with the stand-in key: a NEAR
/// private key, `ed25519:<base58 of the 32-byte seed and the 32-byte public key>`.
pub fn sign(payload: &str, key: &str) -> Result<String, String> {
    let bytes = bs58::decode(key.strip_prefix("ed25519:").unwrap_or(key)).into_vec().map_err(|_| "the stand-in key isn't base58".to_owned())?;
    let seed: [u8; 32] = bytes.get(..32).and_then(|s| s.try_into().ok()).ok_or_else(|| "the stand-in key is too short".to_owned())?;
    let signature = SigningKey::from_bytes(&seed).sign(signed_hash(payload).as_bytes());
    Ok(format!("ed25519:{}", bs58::encode(signature.to_bytes()).into_string()))
}

/// `signTestnetQuote`: the quote text and its signature.
pub fn sign_quote(q: &StandIn, key: &str) -> Result<(String, String), String> {
    sign_quote_priced(q, DepositType::OriginChain, None, key)
}

/// `sign_quote` over `payload_priced`.
pub fn sign_quote_priced(q: &StandIn, deposit_type: DepositType, priced: Option<Priced>, key: &str) -> Result<(String, String), String> {
    let text = payload_priced(q, deposit_type, priced)?;
    let signature = sign(&text, key)?;
    Ok((text, signature))
}
