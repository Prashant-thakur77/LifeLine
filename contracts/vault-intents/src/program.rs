//! v2-beta: what `poke` hands to OutLayer, fixed at init (docs/v2-design.md §3.2).
//!
//! Once the vault's key is deleted, these can never change: the program's hash, the
//! account the request goes to, the limits it runs under and the Hyperliquid API it reads.
//! They live under their own storage key, so the v1 state layout is untouched and a v1
//! vault's state still loads.

use near_sdk::json_types::U128;
use near_sdk::{env, near, AccountId};

/// The two Hyperliquid APIs the program accepts. The vault passes one in every input,
/// so a poker can never choose it.
pub const HL_API_MAINNET: &str = "https://api.hyperliquid.xyz";
pub const HL_API_TESTNET: &str = "https://api.hyperliquid-testnet.xyz";
/// The only target OutLayer can run a pinned `WasmUrl` program with HTTPS on.
pub const BUILD_TARGET: &str = "wasm32-wasip2";
pub const MAX_MIRRORS: usize = 3;
/// OutLayer refuses a `WasmUrl` longer than this.
pub const MAX_URL_LEN: usize = 2048;
/// OutLayer's `get_max_limits` on testnet, 29 November 2026: 500 billion instructions, 180 s.
pub const MAX_INSTRUCTIONS: u64 = 500_000_000_000;
pub const MAX_SECONDS: u32 = 180;
/// The run reads Hyperliquid three times and 1Click twice: under this it would fail on purpose.
pub const MIN_INSTRUCTIONS: u64 = 1_000_000_000;
pub const MIN_SECONDS: u32 = 10;
/// The least a vault may ask a poke to attach: 0.05 NEAR. It can't change once the vault is
/// keyless, and the vault forwards all but POKE_HELD to OutLayer, whose estimate for one run was
/// 0.0245 NEAR on 2 December 2026, so this leaves about twice that. What a run doesn't use is
/// refunded to the poker.
pub const MIN_POKE_DEPOSIT: u128 = 50_000_000_000_000_000_000_000;

const KEY: &[u8] = b"poke_setup";

/// The program, pinned by the SHA-256 of its bytes. Every mirror serves the same file:
/// a dead mirror costs liveness, not safety, because OutLayer refuses bytes that don't match.
#[near(serializers = [borsh, json])]
#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    pub sha256: String,
    pub build_target: String,
    pub urls: Vec<String>,
}

#[near(serializers = [borsh, json])]
#[derive(Clone, Debug, PartialEq)]
pub struct Limits {
    pub max_instructions: u64,
    pub max_memory_mb: u32,
    pub max_execution_seconds: u32,
}

/// The OutLayer secret the program reads its testnet stand-in quote key from.
#[near(serializers = [borsh, json])]
#[derive(Clone, Debug, PartialEq)]
pub struct SecretsRef {
    pub account_id: AccountId,
    pub profile: String,
}

#[near(serializers = [borsh, json])]
#[derive(Clone, Debug, PartialEq)]
pub struct PokeSetup {
    /// The only account `request_execution` goes to: `outlayer.testnet` or `outlayer.near`.
    pub outlayer: AccountId,
    pub program: Program,
    pub limits: Limits,
    pub hl_api: String,
    /// Testnet only. `None` on mainnet, where 1Click signs the quote itself.
    pub secrets_ref: Option<SecretsRef>,
    /// The least a poke must attach, in yoctoNEAR: OutLayer's deposit for these limits,
    /// the deposit address's token storage and the pending poke's own storage.
    pub poke_min_deposit: U128,
}

fn is_lower_hex(value: &str, len: usize) -> bool {
    value.len() == len && value.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn is_profile(value: &str) -> bool {
    (1..=64).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

impl PokeSetup {
    /// Every rule a setup must meet, or the first it breaks.
    pub fn check(&self) -> Result<(), String> {
        let p = &self.program;
        if !is_lower_hex(&p.sha256, 64) {
            return Err("program.sha256 must be 64 lowercase hex characters".into());
        }
        if p.build_target != BUILD_TARGET {
            return Err(format!("program.build_target must be {BUILD_TARGET}"));
        }
        if p.urls.is_empty() || p.urls.len() > MAX_MIRRORS {
            return Err(format!("program.urls must hold 1 to {MAX_MIRRORS} mirrors"));
        }
        for url in &p.urls {
            if !url.starts_with("https://") || url.len() > MAX_URL_LEN || url.contains(char::is_whitespace) {
                return Err(format!("every program url must be https, without spaces, at most {MAX_URL_LEN} bytes"));
            }
        }
        let l = &self.limits;
        if !(MIN_INSTRUCTIONS..=MAX_INSTRUCTIONS).contains(&l.max_instructions) {
            return Err(format!("limits.max_instructions must be {MIN_INSTRUCTIONS} to {MAX_INSTRUCTIONS}"));
        }
        if !(MIN_SECONDS..=MAX_SECONDS).contains(&l.max_execution_seconds) {
            return Err(format!("limits.max_execution_seconds must be {MIN_SECONDS} to {MAX_SECONDS}"));
        }
        if !(64..=1024).contains(&l.max_memory_mb) {
            return Err("limits.max_memory_mb must be 64 to 1024".into());
        }
        if self.hl_api != HL_API_MAINNET && self.hl_api != HL_API_TESTNET {
            return Err(format!("hl_api must be {HL_API_MAINNET} or {HL_API_TESTNET}"));
        }
        match &self.secrets_ref {
            // Without the stand-in key the program asks 1Click for a live quote, which pays
            // Hyperliquid mainnet, so it reads mainnet.
            None if self.hl_api != HL_API_MAINNET => return Err("without secrets_ref, hl_api must be mainnet's".into()),
            Some(s) if !is_profile(&s.profile) => return Err("secrets_ref.profile must be 1 to 64 letters, digits, - or _".into()),
            _ => {}
        }
        if self.poke_min_deposit.0 < MIN_POKE_DEPOSIT {
            return Err("poke_min_deposit must be at least 0.05 NEAR".into());
        }
        Ok(())
    }

    pub fn load() -> Option<Self> {
        env::storage_read(KEY).map(|bytes| near_sdk::borsh::from_slice(&bytes).unwrap_or_else(|_| env::panic_str("the poke setup can't be read")))
    }

    /// Written once, at init.
    pub fn save(&self) {
        let bytes = near_sdk::borsh::to_vec(self).unwrap_or_else(|_| env::panic_str("the poke setup can't be written"));
        env::storage_write(KEY, &bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn testnet_setup() -> PokeSetup {
        let sha256 = "4a4299fb21fafdfe7a70518bc3f3e41bbe73dab1f63ee90e4d4aeffb3320209b".to_string();
        PokeSetup {
            outlayer: "outlayer.testnet".parse().unwrap(),
            program: Program {
                urls: vec![format!("https://test.fastfs.io/lifeline-team.testnet/outlayer.testnet/{sha256}.wasm")],
                sha256,
                build_target: BUILD_TARGET.into(),
            },
            limits: Limits { max_instructions: 2_000_000_000, max_memory_mb: 128, max_execution_seconds: 30 },
            hl_api: HL_API_TESTNET.into(),
            secrets_ref: Some(SecretsRef { account_id: "lifeline-team.testnet".parse().unwrap(), profile: "stand-in".into() }),
            poke_min_deposit: U128(MIN_POKE_DEPOSIT),
        }
    }

    #[test]
    fn accepts_the_testnet_setup_and_a_mainnet_one() {
        assert_eq!(testnet_setup().check(), Ok(()));
        let mainnet = PokeSetup { hl_api: HL_API_MAINNET.into(), secrets_ref: None, ..testnet_setup() };
        assert_eq!(mainnet.check(), Ok(()));
    }

    #[test]
    fn refuses_every_setup_that_breaks_a_rule() {
        let base = testnet_setup;
        let with_program = |f: fn(&mut Program)| {
            let mut s = base();
            f(&mut s.program);
            s
        };
        let cases: Vec<(PokeSetup, &str)> = vec![
            (with_program(|p| p.sha256 = p.sha256.to_uppercase()), "sha256"),
            (with_program(|p| p.sha256.pop().map(drop).unwrap_or(())), "sha256"),
            (with_program(|p| p.build_target = "wasm32-wasip1".into()), "build_target"),
            (with_program(|p| p.urls.clear()), "mirrors"),
            (with_program(|p| p.urls = vec![p.urls[0].clone(); 4]), "mirrors"),
            (with_program(|p| p.urls[0] = p.urls[0].replace("https", "http")), "https"),
            (with_program(|p| p.urls[0].push_str(" x")), "https"),
            (PokeSetup { limits: Limits { max_instructions: 1_000, ..base().limits }, ..base() }, "max_instructions"),
            (PokeSetup { limits: Limits { max_execution_seconds: 1, ..base().limits }, ..base() }, "max_execution_seconds"),
            (PokeSetup { limits: Limits { max_memory_mb: 8, ..base().limits }, ..base() }, "max_memory_mb"),
            (PokeSetup { hl_api: "https://attacker.example".into(), ..base() }, "hl_api"),
            (PokeSetup { secrets_ref: None, ..base() }, "mainnet"),
            (PokeSetup { secrets_ref: Some(SecretsRef { profile: "a/b".into(), ..base().secrets_ref.unwrap() }), ..base() }, "profile"),
            (PokeSetup { poke_min_deposit: U128(0), ..base() }, "poke_min_deposit"),
            (PokeSetup { poke_min_deposit: U128(30_000_000_000_000_000_000_000), ..base() }, "0.05 NEAR"),
            (PokeSetup { poke_min_deposit: U128(MIN_POKE_DEPOSIT - 1), ..base() }, "0.05 NEAR"),
        ];
        for (setup, why) in cases {
            let problem = setup.check().expect_err(why);
            assert!(problem.contains(why), "{problem} should mention {why}");
        }
    }
}
