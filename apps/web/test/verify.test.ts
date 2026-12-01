import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { REFUSED_RESCUE } from "../src/lib/proof";
import {
  DEPLOYMENTS,
  ONE_CLICK_QUOTE_SIGNER,
  VAULT_CODE_HASH,
  calls,
  curlFor,
  describePermission,
  judgeKeeperKeys,
  judgeRefusal,
  judgeVaultCode,
  judgeVaultConfig,
  judgeVaultKeys,
  judgeMainnetRefusals,
  MAINNET_REFUSALS,
  REFUSAL_LAB,
  judgeKeylessVault,
  judgeKeylessRescue,
  KEYLESS_RESCUE,
  NO_CODE_HASH,
  nearAmount,
  snapshotCommit,
  rpc,
  viewResult,
  type AccessKeyInfo,
  type SourceMetadata,
  type TxStatus,
  type Deployment,
  type VaultConfig,
} from "../src/lib/verify";

const VAULT = "vault.lifeline-team.testnet";
const testnet = DEPLOYMENTS.find((d) => d.network === "testnet")!;

// Answers testnet's node gave on 2026-11-09.
const keeperKeys: AccessKeyInfo[] = [
  {
    public_key: "ed25519:H84VL8fNqUNEbXk4mWzMexample",
    access_key: { nonce: 1, permission: { FunctionCall: { allowance: "462134464218885000000000", method_names: ["rescue"], receiver_id: VAULT } } },
  },
];
const fullKey: AccessKeyInfo = { public_key: "ed25519:BJguysEG3qV9example", access_key: { nonce: 1, permission: "FullAccess" } };
const config: VaultConfig = {
  tokens: ["usdc.lifeline-team.testnet"],
  rescue_token: "usdc.lifeline-team.testnet",
  quote_signer: "ed25519:82DdwitgHq5bvhASvXLPn2Anwc2YtJthFYXv616pej8U",
  destination_asset: "1cs_v1:hypercore:hip1:0x6d1e7cde53ba9467b783cb7c530ce054",
  max_quote_age_sec: 120,
};
const b64 = (value: unknown) => btoa(JSON.stringify(value));
/** The refused rescue as testnet's node returns it (trimmed to the fields the check reads). */
const refusedTx: TxStatus = {
  status: { Failure: { ActionError: { index: 0, kind: { FunctionCallError: { ExecutionError: `Smart contract panicked: ${REFUSED_RESCUE.panic}` } } } } },
  transaction: {
    signer_id: "keeper.lifeline-team.testnet",
    public_key: "ed25519:H84VL8fNqUNEbXk4mWzMexample",
    receiver_id: VAULT,
    actions: [{ FunctionCall: { method_name: "rescue", args: b64({ user: "alice.lifeline-team.testnet", deposit_address: "keeper.lifeline-team.testnet", recipient: "0x1111111111111111111111111111111111111111" }) } }],
  },
  receipts_outcome: [
    { outcome: { executor_id: VAULT, status: { Failure: { ActionError: { kind: { FunctionCallError: { ExecutionError: `Smart contract panicked: ${REFUSED_RESCUE.panic}` } } } } } } },
    { outcome: { executor_id: "keeper.lifeline-team.testnet", status: { SuccessValue: "" } } },
  ],
};
const expectedRefusal = { keeper: "keeper.lifeline-team.testnet", vault: VAULT, panic: REFUSED_RESCUE.panic, pointedAt: "keeper.lifeline-team.testnet" };
const noCode = { amount: "1", code_hash: NO_CODE_HASH, storage_usage: 1 };
const reproducible: SourceMetadata = {
  version: "0.1.0",
  link: "https://github.com/Prashant-thakur77/LifeLine/tree/134fd8813baf2d5620f7d4ff24295fc733db2fb4",
  build_info: {
    build_environment: "sourcescan/cargo-near:0.22.0-rust-1.99.1@sha256:c9655eaf7436b90c87ea8b25739f91063032c5c30ba24cfeafe72c142943b5bb",
    build_command: ["cargo", "near", "build", "non-reproducible-wasm", "--locked"],
    contract_path: "contracts/vault",
    source_code_snapshot: "git+https://github.com/Prashant-thakur77/LifeLine?rev=134fd8813baf2d5620f7d4ff24295fc733db2fb4",
  },
};

const rescueKey = (receiver: string, methods: string[]): AccessKeyInfo => ({
  public_key: "ed25519:x",
  access_key: { nonce: 1, permission: { FunctionCall: { allowance: null, method_names: methods, receiver_id: receiver } } },
});

describe("the testnet deployment", () => {
  it("names the refused attack the dashboard shows", () => {
    expect(testnet.refusal).toEqual({ txHash: REFUSED_RESCUE.txHash, signer: REFUSED_RESCUE.signer, panic: REFUSED_RESCUE.panic });
    expect(testnet.vaultCodeHash).toBe(VAULT_CODE_HASH);
    expect(testnet.quoteSigner.isOneClick).toBe(false);
  });
});

describe("judgeKeeperKeys", () => {
  it("proves a keeper whose only key calls rescue on the vault, and whose account has no code", () => {
    const judged = judgeKeeperKeys(keeperKeys, VAULT, noCode);
    expect(judged.verdict).toBe("proven");
    expect(judged.facts[0]?.[1]).toBe(`can only call rescue on ${VAULT} (gas allowance 0.4621 NEAR)`);
  });

  it("fails a full-access key, another method, another contract, any method, or no key at all", () => {
    expect(judgeKeeperKeys([...keeperKeys, fullKey], VAULT, noCode).verdict).toBe("failed");
    expect(judgeKeeperKeys([rescueKey(VAULT, ["rescue", "withdraw"])], VAULT, noCode).verdict).toBe("failed");
    expect(judgeKeeperKeys([rescueKey("usdc.lifeline-team.testnet", ["rescue"])], VAULT, noCode).verdict).toBe("failed");
    expect(judgeKeeperKeys([rescueKey(VAULT, [])], VAULT, noCode).verdict).toBe("failed");
    expect(judgeKeeperKeys([], VAULT, noCode).verdict).toBe("failed");
  });

  it("fails a keeper account with contract code, which could add itself a key", () => {
    expect(judgeKeeperKeys(keeperKeys, VAULT, { ...noCode, code_hash: VAULT_CODE_HASH }).verdict).toBe("failed");
  });
});

describe("judgeVaultCode", () => {
  const onChain = { amount: "1", code_hash: VAULT_CODE_HASH, storage_usage: 1 };

  it("calls our own non-reproducible build trusted: a match only says we built it", () => {
    const judged = judgeVaultCode(onChain, { version: "0.1.0", build_info: null }, VAULT_CODE_HASH);
    expect(judged.verdict).toBe("trusted");
    expect(judged.finding).toMatch(/reproducible/);
    expect(judgeVaultCode(onChain, null, VAULT_CODE_HASH).verdict).toBe("trusted");
  });

  it("proves a reproducible build, and says how to repeat it", () => {
    const judged = judgeVaultCode(onChain, reproducible, VAULT_CODE_HASH);
    expect(judged.verdict).toBe("proven");
    expect(judged.facts).toContainEqual([
      "Rebuild with",
      "git checkout 134fd8813baf2d5620f7d4ff24295fc733db2fb4 && cd contracts/vault && cargo near build reproducible-wasm",
    ]);
  });

  it("fails other code, however it says it was built", () => {
    expect(judgeVaultCode({ ...onChain, code_hash: NO_CODE_HASH }, reproducible, VAULT_CODE_HASH).verdict).toBe("failed");
  });

  it("reads only a git snapshot pinned to a full commit", () => {
    expect(snapshotCommit("git+https://github.com/a/b?rev=134fd8813baf2d5620f7d4ff24295fc733db2fb4")).toEqual({
      repo: "https://github.com/a/b",
      commit: "134fd8813baf2d5620f7d4ff24295fc733db2fb4",
    });
    expect(snapshotCommit("git+https://github.com/a/b?rev=main")).toBeNull();
    expect(snapshotCommit("https://github.com/a/b")).toBeNull();
  });
});

describe("judgeVaultKeys", () => {
  it("calls a vault with a full-access key trusted, not proven, and says what would change that", () => {
    const judged = judgeVaultKeys([fullKey]);
    expect(judged.verdict).toBe("trusted");
    expect(judged.finding).toMatch(/could deploy different code/);
  });

  it("calls any remaining function-call key trusted: one on the vault itself can call its private callbacks", () => {
    const judged = judgeVaultKeys([rescueKey(VAULT, ["on_withdraw_transfer"])]);
    expect(judged.verdict).toBe("trusted");
    expect(judged.finding).toMatch(/private callbacks/);
  });

  it("proves only a vault with no keys at all", () => {
    expect(judgeVaultKeys([]).verdict).toBe("proven");
  });
});

describe("judgeKeylessVault", () => {
  const account = { amount: "1", code_hash: VAULT_CODE_HASH, storage_usage: 1 };
  const metadata: SourceMetadata = { build_info: { build_environment: "img", build_command: [], source_code_snapshot: `git+https://github.com/Prashant-thakur77/LifeLine?rev=${"a".repeat(40)}` } };
  it("is proven only with the same code and no key of any kind", () => {
    expect(judgeKeylessVault(account, metadata, [], VAULT_CODE_HASH).verdict).toBe("proven");
    expect(judgeKeylessVault(account, metadata, [fullKey], VAULT_CODE_HASH).verdict).toBe("failed");
    expect(judgeKeylessVault(account, metadata, [rescueKey(VAULT, ["on_withdraw_transfer"])], VAULT_CODE_HASH).verdict).toBe("failed");
    expect(judgeKeylessVault({ ...account, code_hash: "other" }, metadata, [], VAULT_CODE_HASH).verdict).toBe("failed");
    expect(judgeKeylessVault(account, null, [], VAULT_CODE_HASH).verdict).toBe("trusted");
  });
});

describe("judgeKeylessRescue", () => {
  const { vault, keeper, user } = KEYLESS_RESCUE;
  const expected = { vault, keeper, user, codeHash: VAULT_CODE_HASH };
  const metadata: SourceMetadata = { build_info: { build_environment: "img", build_command: [], source_code_snapshot: `git+https://github.com/Prashant-thakur77/LifeLine?rev=${"a".repeat(40)}` } };
  const locked = { account: { amount: "1", code_hash: VAULT_CODE_HASH, storage_usage: 1 }, metadata, keys: [] };
  // keeper-v2's one key and its rescue, as testnet's archival node answered on 2026-11-29 (trimmed).
  const keeperKey: AccessKeyInfo = {
    public_key: "ed25519:AG5QE7xQJoduwJvqAtCm4JLcm442UwBZpuJBqARNNtEg",
    access_key: { nonce: 279699567000001, permission: { FunctionCall: { allowance: "249054134247611400000000", method_names: ["rescue"], receiver_id: vault } } },
  };
  const rescueOnly = { account: { amount: "1", code_hash: NO_CODE_HASH, storage_usage: 1 }, keys: [keeperKey] };
  const paid: TxStatus = {
    status: { SuccessValue: "dHJ1ZQ==" },
    transaction: {
      signer_id: keeper,
      public_key: keeperKey.public_key,
      receiver_id: vault,
      actions: [{ FunctionCall: { method_name: "rescue", args: b64({ user, token: "usdc.lifeline-team.testnet", amount: "2000000", recipient: "0x1111111111111111111111111111111111111111" }) } }],
    },
  };

  it("is proven by the real rescue: keyless vault, rescue-only keeper, answered true, counted", () => {
    const judged = judgeKeylessRescue(locked, rescueOnly, paid, 1, expected);
    expect(judged.verdict).toBe("proven");
    expect(judged.facts).toContainEqual(["Keys of any kind", "0"]);
    expect(judged.facts).toContainEqual(["The vault answered", "true"]);
    expect(judged.facts).toContainEqual(["Rescues the vault records", "1"]);
  });

  it("fails when the vault holds a key, or runs other code", () => {
    expect(judgeKeylessRescue({ ...locked, keys: [fullKey] }, rescueOnly, paid, 1, expected).verdict).toBe("failed");
    expect(judgeKeylessRescue({ ...locked, account: { ...locked.account, code_hash: "other" } }, rescueOnly, paid, 1, expected).verdict).toBe("failed");
  });

  it("fails when the keeper can do more than rescue on this vault", () => {
    expect(judgeKeylessRescue(locked, { ...rescueOnly, keys: [keeperKey, fullKey] }, paid, 1, expected).verdict).toBe("failed");
    const otherVault: AccessKeyInfo = { ...keeperKey, access_key: { nonce: 1, permission: { FunctionCall: { allowance: null, method_names: ["rescue"], receiver_id: VAULT } } } };
    expect(judgeKeylessRescue(locked, { ...rescueOnly, keys: [otherVault] }, paid, 1, expected).verdict).toBe("failed");
  });

  it("fails a rescue it didn't pay, another sender, another method or user, or none counted", () => {
    const t = paid.transaction!;
    expect(judgeKeylessRescue(locked, rescueOnly, { ...paid, status: { SuccessValue: btoa("false") } }, 1, expected).verdict).toBe("failed");
    expect(judgeKeylessRescue(locked, rescueOnly, { ...paid, status: { Failure: {} } }, 1, expected).verdict).toBe("failed");
    expect(judgeKeylessRescue(locked, rescueOnly, { ...paid, transaction: { ...t, signer_id: user } }, 1, expected).verdict).toBe("failed");
    expect(judgeKeylessRescue(locked, rescueOnly, { ...paid, transaction: { ...t, actions: [{ FunctionCall: { method_name: "withdraw", args: b64({ user }) } }] } }, 1, expected).verdict).toBe("failed");
    expect(judgeKeylessRescue(locked, rescueOnly, { ...paid, transaction: { ...t, actions: [{ FunctionCall: { method_name: "rescue", args: b64({ user: "alice.lifeline-team.testnet" }) } }] } }, 1, expected).verdict).toBe("failed");
    expect(judgeKeylessRescue(locked, rescueOnly, paid, 0, expected).verdict).toBe("failed");
  });
});

describe("judgeVaultConfig", () => {
  it("calls testnet's stand-in quote key trusted, never 1Click's", () => {
    const judged = judgeVaultConfig(config, testnet);
    expect(judged.verdict).toBe("trusted");
    expect(judged.finding).toMatch(/stand-in/);
  });

  it("proves a mainnet vault that trusts 1Click's key", () => {
    const mainnet: Deployment = { ...testnet, network: "mainnet", quoteSigner: { key: ONE_CLICK_QUOTE_SIGNER, isOneClick: true } };
    expect(judgeVaultConfig({ ...config, quote_signer: ONE_CLICK_QUOTE_SIGNER }, mainnet).verdict).toBe("proven");
    expect(judgeVaultConfig(config, mainnet).verdict).toBe("failed");
  });

  it("fails another destination or a longer quote age", () => {
    expect(judgeVaultConfig({ ...config, destination_asset: "1cs_v1:hypercore:erc20:0x1" }, testnet).verdict).toBe("failed");
    expect(judgeVaultConfig({ ...config, max_quote_age_sec: 600 }, testnet).verdict).toBe("failed");
  });
});

describe("judgeRefusal", () => {
  it("proves the vault's refusal of the keeper's rescue that paid itself", () => {
    const judged = judgeRefusal(refusedTx, expectedRefusal);
    expect(judged.verdict).toBe("proven");
    expect(judged.facts).toContainEqual(["Money pointed at", "keeper.lifeline-team.testnet"]);
    expect(judged.facts).toContainEqual(["Refused by", VAULT]);
  });

  it("fails a transaction from another account, to another contract, or another method", () => {
    const t = refusedTx.transaction!;
    expect(judgeRefusal({ ...refusedTx, transaction: { ...t, signer_id: "alice.lifeline-team.testnet" } }, expectedRefusal).verdict).toBe("failed");
    expect(judgeRefusal({ ...refusedTx, transaction: { ...t, receiver_id: "usdc.lifeline-team.testnet" } }, expectedRefusal).verdict).toBe("failed");
    const withdraw = [{ FunctionCall: { method_name: "withdraw", args: t.actions![0] && typeof t.actions![0] === "object" ? t.actions![0].FunctionCall!.args : "" } }];
    expect(judgeRefusal({ ...refusedTx, transaction: { ...t, actions: withdraw } }, expectedRefusal).verdict).toBe("failed");
  });

  it("fails a rescue that didn't point the money at the keeper", () => {
    const honest = [{ FunctionCall: { method_name: "rescue", args: b64({ deposit_address: "a".repeat(64) }) } }];
    expect(judgeRefusal({ ...refusedTx, transaction: { ...refusedTx.transaction!, actions: honest } }, expectedRefusal).verdict).toBe("failed");
  });

  it("judges any lab attack the same way, without a deposit address to match", () => {
    const { pointedAt: _ignored, ...anyAttack } = expectedRefusal;
    const honest = [{ FunctionCall: { method_name: "rescue", args: b64({ deposit_address: "a".repeat(64) }) } }];
    const judged = judgeRefusal({ ...refusedTx, transaction: { ...refusedTx.transaction!, actions: honest } }, anyAttack);
    expect(judged.verdict).toBe("proven");
    expect(judged.finding).toMatch(/refused it with exactly this answer/);
    expect(judgeRefusal(refusedTx, { ...anyAttack, panic: "OVER_PER_RESCUE: over this user's limit per rescue" }).verdict).toBe("failed");
  });

  it("ties a lab result to its own attack: the target user and the attack's quote id", () => {
    const { pointedAt: _ignored, ...anyAttack } = expectedRefusal;
    const lab = [{ FunctionCall: { method_name: "rescue", args: b64({ user: "bob.lifeline-team.testnet", quote_id: "lab-over-cap-1", deposit_address: "a".repeat(64) }) } }];
    const tx = { ...refusedTx, transaction: { ...refusedTx.transaction!, actions: lab } };
    expect(judgeRefusal(tx, { ...anyAttack, user: "bob.lifeline-team.testnet", quoteIdPrefix: "lab-over-cap-" }).verdict).toBe("proven");
    expect(judgeRefusal(tx, { ...anyAttack, user: "alice.lifeline-team.testnet", quoteIdPrefix: "lab-over-cap-" }).verdict).toBe("failed");
    expect(judgeRefusal(tx, { ...anyAttack, user: "bob.lifeline-team.testnet", quoteIdPrefix: "lab-stale-quote-" }).verdict).toBe("failed");
  });

  it("fails a transaction that went through, or failed for another reason or elsewhere", () => {
    expect(judgeRefusal({ ...refusedTx, status: { SuccessValue: "" }, receipts_outcome: [] }, expectedRefusal).verdict).toBe("failed");
    const paused = { Failure: { ActionError: { kind: { FunctionCallError: { ExecutionError: "Smart contract panicked: PAUSED: this user has paused rescues" } } } } };
    expect(judgeRefusal({ ...refusedTx, receipts_outcome: [{ outcome: { executor_id: VAULT, status: paused } }] }, expectedRefusal).verdict).toBe("failed");
    const elsewhere = { outcome: { executor_id: "usdc.lifeline-team.testnet", status: refusedTx.receipts_outcome![0]!.outcome!.status! } };
    expect(judgeRefusal({ ...refusedTx, receipts_outcome: [elsewhere] }, expectedRefusal).verdict).toBe("failed");
  });
});

describe("the requests themselves", () => {
  it("are plain JSON-RPC, shown as curl commands anyone can run", () => {
    const command = curlFor("https://test.rpc.fastnear.com", calls.keys("keeper.lifeline-team.testnet"));
    expect(command).toBe(
      `curl -s https://test.rpc.fastnear.com -H 'content-type: application/json' -d '{"jsonrpc":"2.0","id":"verify","method":"query","params":{"request_type":"view_access_key_list","finality":"final","account_id":"keeper.lifeline-team.testnet"}}'`,
    );
    expect(calls.view(VAULT, "get_config").params.args_base64).toBe("e30=");
    expect(calls.tx("h", "s")).toEqual({ method: "tx", params: { tx_hash: "h", sender_account_id: "s", wait_until: "FINAL" } });
  });

  it("send exactly that request and hand back the result, or the node's error", async () => {
    let sent: { url: string; body: string } | null = null;
    const ok = (async (url: string, init: RequestInit) => {
      sent = { url, body: String(init.body) };
      return Response.json({ jsonrpc: "2.0", id: "verify", result: { keys: [] } });
    }) as typeof fetch;
    expect(await rpc("https://rpc.test", calls.keys("a.testnet"), ok)).toEqual({ keys: [] });
    expect(JSON.parse(sent!.body)).toEqual({ jsonrpc: "2.0", id: "verify", ...calls.keys("a.testnet") });

    const unknown = (async () => Response.json({ error: { cause: { name: "UNKNOWN_ACCOUNT" }, data: "no such account" } })) as unknown as typeof fetch;
    await expect(rpc("https://rpc.test", calls.account("x.testnet"), unknown)).rejects.toMatchObject({ reason: "UNKNOWN_ACCOUNT" });
    const down = (async () => new Response("", { status: 502 })) as unknown as typeof fetch;
    await expect(rpc("https://rpc.test", calls.account("x.testnet"), down)).rejects.toThrow(/502/);
  });

  it("decode a view's bytes, and surface a contract error", () => {
    const bytes = Array.from(new TextEncoder().encode(JSON.stringify(config)));
    expect(viewResult({ result: bytes })).toEqual(config);
    expect(() => viewResult({ error: "MethodNotFound" })).toThrow(/MethodNotFound/);
  });
});

describe("plain words for keys and amounts", () => {
  it("say what a key can do", () => {
    expect(describePermission("FullAccess")).toMatch(/deploy code/);
    expect(describePermission({ FunctionCall: { allowance: null, method_names: [], receiver_id: VAULT } })).toBe(
      `can call any method on ${VAULT} (gas allowance no limit)`,
    );
  });

  it("show NEAR to four places", () => {
    expect(nearAmount("462134464218885000000000")).toBe("0.4621 NEAR");
    expect(nearAmount("3513806112272484499999974")).toBe("3.5138 NEAR");
    expect(nearAmount(null)).toBe("no limit");
  });
});

describe("the refused attack's lookup", () => {
  it("reads it from an archival node, since regular nodes drop transactions after a few days", () => {
    for (const d of DEPLOYMENTS) expect(d.archivalRpcUrl).toMatch(/^https:\/\/archival-rpc\./);
  });
});

describe("the deployments the verify page checks", () => {
  it("checks the mainnet vault against 1Click's own key, and the testnet vault with its recorded refusal", async () => {
    const { DEPLOYMENTS, ONE_CLICK_QUOTE_SIGNER, VAULT_CODE_HASH } = await import("../src/lib/verify");
    const mainnet = DEPLOYMENTS.find((d) => d.network === "mainnet");
    expect(mainnet?.vault).toBe("vault.lifeline-hq.near");
    expect(mainnet?.keeper).toBe("keeper.lifeline-hq.near");
    expect(mainnet?.quoteSigner).toEqual({ key: ONE_CLICK_QUOTE_SIGNER, isOneClick: true });
    expect(mainnet?.vaultCodeHash).toBe(VAULT_CODE_HASH);
    expect(DEPLOYMENTS.find((d) => d.network === "testnet")?.refusal).not.toBeNull();
  });
});

describe("judgeMainnetRefusals", () => {
  const txs = JSON.parse(readFileSync(new URL("./fixtures/mainnet-refusals.json", import.meta.url), "utf8")) as TxStatus[];
  const record = JSON.parse(readFileSync(new URL("../../../research/mainnet/refusals.json", import.meta.url), "utf8")) as { user: string; results: { id: string; tx: string; refusal: string; reserve_after: string; rescue_count_after: number }[] };
  it("lists the five attacks as research/mainnet/refusals.json records them", () => {
    expect(MAINNET_REFUSALS.map((r) => [r.id, r.txHash, r.panic])).toEqual(record.results.map((r) => [r.id, r.tx, r.refusal]));
    expect(REFUSAL_LAB.user).toBe(record.user);
    expect(record.results.every((r) => r.reserve_after === "1148452" && r.rescue_count_after === REFUSAL_LAB.rescueCount)).toBe(true);
  });
  it("proves all five from the transactions mainnet's archival node returned", () => {
    const judged = judgeMainnetRefusals(txs);
    expect(judged.verdict).toBe("proven");
    expect(judged.facts.slice(0, 5).map(([, v]) => v)).toEqual(["refused: RECIPIENT_MISMATCH", "refused: OVER_PER_RESCUE", "refused: DEPOSIT_REUSED", "refused: BAD_QUOTE", "refused: BAD_QUOTE"]);
    expect(judged.facts).toContainEqual(["Reserve after all five", "unchanged at 1.148452 USDC"]);
  });
  it("fails when any one is missing, succeeded or answered differently", () => {
    expect(judgeMainnetRefusals(txs.slice(0, 4)).verdict).toBe("failed");
    const succeeded = txs.map((t, i) => (i === 2 ? { ...t, status: { SuccessValue: "" } } : t));
    expect(judgeMainnetRefusals(succeeded).verdict).toBe("failed");
    expect(judgeMainnetRefusals([txs[1]!, txs[0]!, ...txs.slice(2)]).verdict).toBe("failed");
  });
});
