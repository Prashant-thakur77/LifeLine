//! The mainnet refusal lab (research/mainnet/REFUSALS.md), rehearsed on a copy of the
//! mainnet vault: its whole state, read with `view_state` at one block
//! (fixtures/mainnet-vault-state.json), patched into a sandbox account of the same name.
//! The keeper here holds what `keeper.lifeline-hq.near` holds on mainnet: one
//! function-call key for `rescue` on the vault. Each attack is sent with 60 Tgas, as on
//! mainnet, and must be refused with exactly the message the lab expects, leaving the
//! reserve and the rescue count unchanged.
//!
//! By default the vault's code is built from this source, which is the source of the
//! deployed build (commit 37e98488). Set MAINNET_VAULT_WASM to a file holding the bytes
//! deployed on mainnet (`view_code`, code hash FUWd4fuXeaL5eu5k6YfkmufXfm7T8uq7gDD6PvuuzAnq)
//! to run those exact bytes instead.

use near_sdk::base64::{engine::general_purpose::STANDARD, Engine};
use near_workspaces::network::Sandbox;
use near_workspaces::result::ExecutionFinalResult;
use near_workspaces::types::{AccessKey, AccountDetailsPatch, Gas, KeyType, NearToken, SecretKey};
use near_workspaces::{Account, AccountId, Worker};
use serde_json::{json, Value};

const VAULT: &str = "vault.lifeline-hq.near";
const KEEPER: &str = "keeper.lifeline-hq.near";
/// The team's own account: every attack but the reused deposit address points the money here.
const OURS: &str = "lifeline-hq.near";
const DEAD: &str = "0x000000000000000000000000000000000000dEaD";
const USER: &str = "3d6e0c641a8a2504385f51080f0ee3ac0918a487182d37c11246a1ab460cdc6a";
const RESERVE: &str = "1148452";

/// One attack: the `rescue` arguments, and the refusal it must get.
pub struct Attack {
    pub id: &'static str,
    pub args: Value,
    pub expect: &'static str,
}

fn fixture(text: &str) -> Value {
    serde_json::from_str(text).expect("fixture is JSON")
}

/// The five attacks, built from the real mainnet rescue of 14 November 2026. Every amount
/// is at least 2 USDC, above the 1.148452 USDC reserve, so even an attack that passed every
/// other check would be refused for the reserve.
pub fn attacks() -> Vec<Attack> {
    let real = fixture(include_str!("fixtures/mainnet-rescue-2026-11-14.json"))["args"].clone();
    let paid = real["deposit_address"].as_str().unwrap().to_owned();
    let quote = real["quote"].as_str().unwrap().to_owned();
    assert!(quote.contains(&paid), "the signed quote names the deposit address it was paid to");
    let with = |id: &str, changes: Value| {
        let mut args = real.clone();
        args["deposit_address"] = json!(OURS);
        args["quote_id"] = json!(format!("refusal-lab-{id}"));
        for (k, v) in changes.as_object().unwrap() {
            args[k] = v.clone();
        }
        args
    };
    vec![
        Attack { id: "wrong-recipient", args: with("wrong-recipient", json!({ "recipient": DEAD })), expect: "RECIPIENT_MISMATCH: the recipient isn't this user's Hyperliquid address" },
        Attack { id: "over-cap", args: with("over-cap", json!({ "amount": "3000001" })), expect: "OVER_PER_RESCUE: over this user's limit per rescue" },
        Attack { id: "reused-deposit", args: with("reused-deposit", json!({ "deposit_address": paid })), expect: "DEPOSIT_REUSED: this deposit address was already paid" },
        Attack {
            id: "edited-quote",
            args: with("edited-quote", json!({ "quote": quote.replace(&paid, OURS) })),
            expect: "BAD_QUOTE: 1Click didn't sign this quote",
        },
        Attack {
            id: "replayed-quote",
            args: with("replayed-quote", json!({})),
            expect: "BAD_QUOTE: its deposit address isn't the one this rescue pays; it's more than 2 minutes old",
        },
    ]
}

/// The text after "Smart contract panicked: " in a failed call.
fn refusal(result: ExecutionFinalResult) -> String {
    let text = format!("{:?}", result.into_result().expect_err("the attack must be refused"));
    let start = text.find("Smart contract panicked: ").expect("refused by a panic") + "Smart contract panicked: ".len();
    let rest = &text[start..];
    rest[..rest.find("\")").unwrap_or(rest.len())].to_owned()
}

async fn replica() -> anyhow::Result<(Worker<Sandbox>, Account)> {
    let worker = near_workspaces::sandbox().await?;
    let snapshot = fixture(include_str!("fixtures/mainnet-vault-state.json"));
    let wasm = match std::env::var("MAINNET_VAULT_WASM") {
        Ok(path) => std::fs::read(path)?,
        Err(_) => near_workspaces::compile_project("./").await?,
    };
    let values: Vec<(Vec<u8>, Vec<u8>)> = snapshot["values"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| (STANDARD.decode(v["key"].as_str().unwrap()).unwrap(), STANDARD.decode(v["value"].as_str().unwrap()).unwrap()))
        .collect();
    let vault: AccountId = VAULT.parse()?;
    worker
        .patch(&vault)
        .account(AccountDetailsPatch::default().balance(NearToken::from_millinear(2_594)).storage_usage(241_940))
        .code(&wasm)
        .states(values.iter().map(|(k, v)| (k.as_slice(), v.as_slice())))
        .transact()
        .await?;

    let keeper_id: AccountId = KEEPER.parse()?;
    let key = SecretKey::from_random(KeyType::ED25519);
    worker
        .patch(&keeper_id)
        .account(AccountDetailsPatch::default().balance(NearToken::from_millinear(148)).storage_usage(223))
        .access_key(key.public_key(), AccessKey::function_call_access(&vault, &["rescue"], None))
        .transact()
        .await?;
    Ok((worker.clone(), Account::from_secret_key(keeper_id, key, &worker)))
}

async fn view(worker: &Worker<Sandbox>, method: &str, args: Value) -> anyhow::Result<Value> {
    Ok(worker.view(&VAULT.parse()?, method).args_json(args).await?.json()?)
}

#[tokio::test]
async fn the_mainnet_vaults_copy_refuses_all_five_attacks_and_moves_nothing() -> anyhow::Result<()> {
    let (worker, keeper) = replica().await?;
    let user = json!({ "user": USER });
    let reserve_before = view(&worker, "get_reserve", user.clone()).await?;
    let rescues_before = view(&worker, "get_rescues", json!({ "user": USER, "from": 0, "limit": 10 })).await?;
    assert_eq!(reserve_before["17208628f84f5d6ad33f0da3bbbeb27ffcb398eac501a31bd6ad2011e36133a1"], RESERVE, "the snapshot is the state the lab was planned on");
    assert_eq!(view(&worker, "get_rescue_count", user.clone()).await?, json!(1));

    // The mainnet lab sends exactly these arguments (research/mainnet/refusal-attacks.json).
    if let Ok(path) = std::env::var("REFUSAL_ARGS_OUT") {
        let list: Vec<Value> = attacks().iter().map(|a| json!({ "id": a.id, "expect": a.expect, "args": a.args })).collect();
        std::fs::write(path, serde_json::to_string_pretty(&list)? + "\n")?;
    }

    for attack in attacks() {
        let result = keeper.call(&VAULT.parse()?, "rescue").args_json(&attack.args).gas(Gas::from_tgas(60)).transact().await?;
        let burnt = result.total_gas_burnt;
        let got = refusal(result);
        println!("{}: {:.2} Tgas burnt, refused: {got}", attack.id, burnt.as_gas() as f64 / 1e12);
        assert_eq!(got, attack.expect, "{}", attack.id);
    }

    assert_eq!(view(&worker, "get_reserve", user.clone()).await?, reserve_before);
    assert_eq!(view(&worker, "get_rescue_count", user).await?, json!(1));
    assert_eq!(view(&worker, "get_rescues", json!({ "user": USER, "from": 0, "limit": 10 })).await?, rescues_before);
    Ok(())
}
