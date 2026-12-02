"use client";

import type { AttestationResponse } from "@lifeline/shared";
import Link from "next/link";
import { useSearchParams } from "next/navigation";
import { useCallback, useEffect, useState, type ReactNode } from "react";
import {
  checkKeyLive,
  checkProofOffline,
  ledgerShows,
  loadIntel,
  randomNonce,
  type LiveCheck,
  type OfflineCheck,
  type ProvedRecord,
  type Step,
} from "../lib/answer-proof";
import { DEMO_USER, keeperUrlFor } from "../lib/config";
import { config } from "../lib/env";
import { timeAgo } from "../lib/format";
import { KeeperError, keeper } from "../lib/keeper";
import { nearblocksAccount, nearblocksTx, pageHref } from "../lib/links";
import { RpcError } from "../lib/near-rpc";
import {
  DEPLOYMENTS,
  KEYLESS_RESCUE,
  KEYLESS_VAULT,
  MAINNET_REFUSALS,
  REFUSAL_LAB,
  judgeMainnetRefusals,
  refusalCode,
  calls,
  curlFor,
  judgeKeeperKeys,
  judgeKeylessRescue,
  judgeKeylessVault,
  judgeRefusal,
  judgeVaultCode,
  judgeVaultConfig,
  judgeVaultKeys,
  rpc,
  viewResult,
  type AccessKeyInfo,
  type AccountView,
  type Deployment,
  type Judged,
  type RpcCall,
  type SourceMetadata,
  type TxStatus,
  type Verdict,
  type VaultConfig,
} from "../lib/verify";
import { checkReceipts, loadWitness, saveWitness } from "../lib/receipts";
import { ATTESTED_RUN, KEYLESS_POKE, OUTLAYER_ACCOUNTS, OUTLAYER_API, V2_PROGRAM, V2_VAULT, judgeAttestedRun, judgeKeylessPoke, judgeOutlayerKeys, judgeProgramBytes, judgeVaultProgram, sha256Hex, type AttestationRecord, type PokeTx, type ProgramSetup } from "../lib/v2beta";
import { MAINNET_SETTLEMENT, V3_KEYLESS_POKE, judgeMainnetSettlement, judgeV3KeylessPoke, type KeyDeletionTx, type LedgerUpdate, type OneClickStatus } from "../lib/v3";
import { Stamp, type StampKind } from "./Stamp";
import { Button, Card, CopyButton, ExternalLink, Notice, PageHeader, Skeleton, cx } from "./ui";

/** A claim's state for the summary: settled (a verdict, or no answer) or still checking; "nothing to check" leaves the count. */
type Reported = Verdict | "error" | "checking" | "nothing to check";
type Report = (key: string, state: Reported) => void;

type Outcome = { status: "checking" } | { status: "done"; judged: Judged } | { status: "error"; message: string };

const message = (error: unknown) => (error instanceof Error ? error.message : "Something went wrong.");
const reported = (outcome: Outcome): Reported => (outcome.status === "done" ? outcome.judged.verdict : outcome.status);

/** Runs `work` on mount and again whenever `run` changes. */
function useCheck(work: () => Promise<Judged>, run: number): Outcome {
  const [outcome, setOutcome] = useState<Outcome>({ status: "checking" });
  // The work for a card never changes; `run` is what asks for it again.
  const stable = useCallback(work, []);
  useEffect(() => {
    let live = true;
    setOutcome({ status: "checking" });
    stable().then(
      (judged) => live && setOutcome({ status: "done", judged }),
      (error: unknown) => live && setOutcome({ status: "error", message: message(error) }),
    );
    return () => {
      live = false;
    };
  }, [run, stable]);
  return outcome;
}

function Disclosure({ summary, children }: { summary: string; children: ReactNode }) {
  return (
    <details className="group/d mt-4 border-t-2 border-dashed border-ink/15 pt-3">
      <summary className="cursor-pointer list-none text-[13px] font-semibold text-ink-2 hover:text-ink [&::-webkit-details-marker]:hidden">
        <span className="mr-1.5 inline-block transition-transform group-open/d:rotate-90" aria-hidden>
          ›
        </span>
        {summary}
      </summary>
      {children}
    </details>
  );
}

/** What the browser sent, so anyone can send it again without this page. */
function Asked({ rpcUrl, requests }: { rpcUrl: string; requests: RpcCall[] }) {
  const commands = requests.map((call) => curlFor(rpcUrl, call));
  return (
    <Disclosure summary={`What your browser asked, as ${commands.length === 1 ? "a command" : "commands"} you can run`}>
      <div className="mt-3 space-y-2">
        {commands.map((command) => (
          <div key={command} className="flex flex-col gap-2 sm:flex-row sm:items-start">
            <pre className="min-w-0 flex-1 overflow-x-auto rounded-md border-2 border-ink/15 bg-paper px-3 py-2.5 font-mono text-[11.5px] leading-relaxed text-ink-2">{command}</pre>
            <CopyButton value={command} label="Copy" />
          </div>
        ))}
      </div>
    </Disclosure>
  );
}

function Facts({ facts }: { facts: [string, string][] }) {
  if (facts.length === 0) return null;
  return (
    <dl className="mt-3 space-y-2 font-readout text-[12px] leading-snug">
      {facts.map(([label, value], i) => (
        <div key={`${label}-${i}`}>
          <dt className="break-all text-[11px] text-muted">{label}</dt>
          <dd className="break-words text-ink-2 [overflow-wrap:anywhere]">{value}</dd>
        </div>
      ))}
    </dl>
  );
}

function CheckCard({
  claim,
  outcome,
  rpcUrl,
  requests,
  links,
}: {
  claim: string;
  outcome: Outcome;
  rpcUrl: string;
  requests: RpcCall[];
  links?: { label: string; href: string }[];
}) {
  return (
    <Card className="p-5 sm:p-6">
      <div className="flex items-start justify-between gap-4">
        <h3 className="text-[18px] font-bold leading-snug text-ink">{claim}</h3>
        <Stamp kind={outcome.status === "done" ? outcome.judged.verdict : outcome.status} />
      </div>
      {outcome.status === "checking" ? (
        <div className="mt-3 space-y-2" aria-hidden>
          <Skeleton className="h-4 w-11/12" />
          <Skeleton className="h-4 w-2/3" />
        </div>
      ) : outcome.status === "error" ? (
        <p className="mt-2 text-[14.5px] leading-relaxed text-body">The node didn&apos;t answer: {outcome.message} That says nothing either way; run the checks again in a moment.</p>
      ) : (
        <>
          <p className="mt-2 text-[14.5px] leading-relaxed text-body">{outcome.judged.finding}</p>
          <Facts facts={outcome.judged.facts} />
        </>
      )}
      {links && links.length > 0 ? (
        <p className="mt-3 flex flex-wrap gap-x-4 gap-y-1 text-[13px]">
          {links.map((link) => (
            <ExternalLink key={link.href} href={link.href}>
              {link.label}
            </ExternalLink>
          ))}
        </p>
      ) : null}
      {requests.length > 0 ? <Asked rpcUrl={rpcUrl} requests={requests} /> : null}
    </Card>
  );
}

type Keys = { keys: AccessKeyInfo[] };
type ViewAnswer = { result?: number[]; error?: string };

/** NEP-330 metadata, or null for a contract that doesn't implement it. */
async function sourceMetadata(d: Pick<Deployment, "rpcUrl" | "vault">): Promise<SourceMetadata | null> {
  try {
    return viewResult<SourceMetadata>(await rpc<ViewAnswer>(d.rpcUrl, calls.view(d.vault, "contract_source_metadata")));
  } catch (error) {
    if (error instanceof RpcError && error.reason === "CONTRACT_ERROR") return null;
    throw error;
  }
}

/** The five things the chain itself can settle about one deployment. */
function DeploymentChecks({ d, run, onReport }: { d: Deployment; run: number; onReport: Report }) {
  const keeperKeys = useCheck(async () => {
    const [keys, account] = await Promise.all([rpc<Keys>(d.rpcUrl, calls.keys(d.keeper)), rpc<AccountView>(d.rpcUrl, calls.account(d.keeper))]);
    return judgeKeeperKeys(keys.keys, d.vault, account);
  }, run);
  const code = useCheck(async () => {
    const [account, metadata] = await Promise.all([rpc<AccountView>(d.rpcUrl, calls.account(d.vault)), sourceMetadata(d)]);
    return judgeVaultCode(account, metadata, d.vaultCodeHash);
  }, run);
  const vaultKeys = useCheck(async () => judgeVaultKeys((await rpc<Keys>(d.rpcUrl, calls.keys(d.vault))).keys), run);
  const vaultConfig = useCheck(async () => judgeVaultConfig(viewResult<VaultConfig>(await rpc<ViewAnswer>(d.rpcUrl, calls.view(d.vault, "get_config"))), d), run);
  const refusal = useCheck(async () => {
    if (d.refusal === null) throw new Error("No refused attack is recorded on this network yet.");
    const tx = await rpc<TxStatus>(d.archivalRpcUrl, calls.tx(d.refusal.txHash, d.refusal.signer));
    return judgeRefusal(tx, { keeper: d.keeper, vault: d.vault, panic: d.refusal.panic, pointedAt: d.keeper });
  }, run);

  const states = d.refusal ? { keeperKeys, code, vaultKeys, vaultConfig, refusal } : { keeperKeys, code, vaultKeys, vaultConfig };
  // One string of every card's state (states is a new object each render): the effect reports only when one changes.
  const summary = Object.entries(states).map(([key, outcome]) => `${key}=${reported(outcome)}`).join(",");
  useEffect(() => {
    for (const [key, outcome] of Object.entries(states)) onReport(`${d.network}:${key}`, reported(outcome));
  }, [summary, d.network, onReport]);

  return (
    <div className="grid gap-5 lg:grid-cols-6 [&>*]:min-w-0 [&>*]:lg:col-span-3 [&>*:nth-child(-n+3)]:lg:col-span-2">
      <CheckCard
        claim="The keeper can only call rescue"
        outcome={keeperKeys}
        rpcUrl={d.rpcUrl}
        requests={[calls.keys(d.keeper), calls.account(d.keeper)]}
        links={[{ label: d.keeper, href: nearblocksAccount(d.keeper, d.network) }]}
      />
      <CheckCard
        claim="The vault runs the code in this repo"
        outcome={code}
        rpcUrl={d.rpcUrl}
        requests={[calls.account(d.vault), calls.view(d.vault, "contract_source_metadata")]}
        links={[{ label: d.vault, href: nearblocksAccount(d.vault, d.network) }]}
      />
      {d.refusal ? (
        <CheckCard
          claim="A hacked keeper was refused, on chain"
          outcome={refusal}
          rpcUrl={d.archivalRpcUrl}
          requests={[calls.tx(d.refusal.txHash, d.refusal.signer)]}
          links={[{ label: "The transaction", href: nearblocksTx(d.refusal.txHash, d.network) }]}
        />
      ) : null}
      <CheckCard claim="The vault takes quotes from one key" outcome={vaultConfig} rpcUrl={d.rpcUrl} requests={[calls.view(d.vault, "get_config")]} />
      <CheckCard claim="Nobody can swap the vault's code" outcome={vaultKeys} rpcUrl={d.rpcUrl} requests={[calls.keys(d.vault)]} />
    </div>
  );
}

/** A testnet vault nobody holds a key to. */
function KeylessCheck({ run, onReport }: { run: number; onReport: Report }) {
  const d = { ...DEPLOYMENTS.find((x) => x.network === "testnet")!, vault: KEYLESS_VAULT };
  const outcome = useCheck(async () => {
    const [account, metadata, keys] = await Promise.all([rpc<AccountView>(d.rpcUrl, calls.account(d.vault)), sourceMetadata(d), rpc<Keys>(d.rpcUrl, calls.keys(d.vault))]);
    return judgeKeylessVault(account, metadata, keys.keys, d.vaultCodeHash);
  }, run);
  const outcomeReported = reported(outcome);
  useEffect(() => onReport("keyless", outcomeReported), [outcomeReported, onReport]);
  return (
    <CheckCard
      claim="Nobody holds a key to this vault"
      outcome={outcome}
      rpcUrl={d.rpcUrl}
      requests={[calls.account(d.vault), calls.keys(d.vault), calls.view(d.vault, "contract_source_metadata")]}
      links={[
        { label: d.vault, href: nearblocksAccount(d.vault, "testnet") },
        { label: "Its last key deleted", href: nearblocksTx("4rdU2Lz8vxRbEgrRvjUFrFNW8nZesycmPVoxB4hV3jGx", "testnet") },
        { label: "A withdrawal after that", href: nearblocksTx("EtNB71ewYdAjUq6U61DXQQEjLLak8BL46g53VQFNP9vr", "testnet") },
      ]}
    />
  );
}

/** Another keyless testnet vault, and the rescue its rescue-only keeper sent it. */
function KeylessRescueCheck({ run, onReport }: { run: number; onReport: Report }) {
  const testnet = DEPLOYMENTS.find((x) => x.network === "testnet")!;
  // The archival node keeps the rescue transaction, which regular nodes drop after a few days, and answers the views too.
  const rpcUrl = testnet.archivalRpcUrl;
  const { vault, keeper, user, rescueTx, keyDeletedTx } = KEYLESS_RESCUE;
  const outcome = useCheck(async () => {
    const [account, metadata, vaultKeys, keeperAccount, keeperKeys, tx, count] = await Promise.all([
      rpc<AccountView>(rpcUrl, calls.account(vault)),
      sourceMetadata({ rpcUrl, vault }),
      rpc<Keys>(rpcUrl, calls.keys(vault)),
      rpc<AccountView>(rpcUrl, calls.account(keeper)),
      rpc<Keys>(rpcUrl, calls.keys(keeper)),
      rpc<TxStatus>(rpcUrl, calls.tx(rescueTx, keeper)),
      rpc<ViewAnswer>(rpcUrl, calls.view(vault, "get_rescue_count", { user })),
    ]);
    return judgeKeylessRescue({ account, metadata, keys: vaultKeys.keys }, { account: keeperAccount, keys: keeperKeys.keys }, tx, viewResult<number>(count), {
      vault,
      keeper,
      user,
      codeHash: testnet.vaultCodeHash,
    });
  }, run);
  const outcomeReported = reported(outcome);
  useEffect(() => onReport("keyless-rescue", outcomeReported), [outcomeReported, onReport]);
  return (
    <CheckCard
      claim="Keyless vault, first test rescue"
      outcome={outcome}
      rpcUrl={rpcUrl}
      requests={[
        calls.account(vault),
        calls.keys(vault),
        calls.view(vault, "contract_source_metadata"),
        calls.keys(keeper),
        calls.account(keeper),
        calls.tx(rescueTx, keeper),
        calls.view(vault, "get_rescue_count", { user }),
      ]}
      links={[
        { label: vault, href: nearblocksAccount(vault, "testnet") },
        { label: "Its last key deleted", href: nearblocksTx(keyDeletedTx, "testnet") },
        { label: "The rescue", href: nearblocksTx(rescueTx, "testnet") },
      ]}
    />
  );
}

/** The five attacks on the mainnet vault (REFUSALS.md), checked live from an archival node. */
function MainnetRefusalsCheck({ run, onReport }: { run: number; onReport: Report }) {
  const rpcUrl = DEPLOYMENTS.find((x) => x.network === "mainnet")!.archivalRpcUrl;
  const requests = MAINNET_REFUSALS.map((r) => calls.tx(r.txHash, REFUSAL_LAB.keeper));
  const outcome = useCheck(async () => judgeMainnetRefusals(await Promise.all(requests.map((call) => rpc<TxStatus>(rpcUrl, call)))), run);
  const outcomeReported = reported(outcome);
  useEffect(() => onReport("mainnet-refusals", outcomeReported), [outcomeReported, onReport]);
  return (
    <CheckCard
      claim="Five attacks with the keeper's own key, all refused"
      outcome={outcome}
      rpcUrl={rpcUrl}
      requests={requests}
      links={MAINNET_REFUSALS.map((r, i) => ({ label: `${i + 1}. ${r.label}: ${refusalCode(r.panic)}`, href: nearblocksTx(r.txHash, "mainnet") }))}
    />
  );
}

/** E4: the keyless v2-beta vault paid a rescue a stranger's poke started, read live from an archival node. */
function KeylessPokeCheck({ run, onReport }: { run: number; onReport: Report }) {
  // The archival node keeps the poke transaction, which regular nodes drop after a few days, and answers the views too.
  const rpcUrl = DEPLOYMENTS.find((x) => x.network === "testnet")!.archivalRpcUrl;
  const { vault, poker, txHash, token, keyDeletedTx } = KEYLESS_POKE;
  const outcome = useCheck(async () => {
    const [account, keys, tx] = await Promise.all([rpc<AccountView>(rpcUrl, calls.account(vault)), rpc<Keys>(rpcUrl, calls.keys(vault)), rpc<PokeTx>(rpcUrl, calls.tx(txHash, poker))]);
    const rescue = tx.receipts_outcome
      ?.flatMap((o) => (o.outcome?.executor_id === vault ? (o.outcome.logs ?? []) : []))
      .find((line) => line.includes('"event":"rescue"'));
    const depositAddress = rescue ? (JSON.parse(rescue.slice("EVENT_JSON:".length)) as { data: { deposit_address?: string }[] }).data[0]?.deposit_address : undefined;
    const balance = depositAddress ? viewResult<string>(await rpc<ViewAnswer>(rpcUrl, calls.view(token, "ft_balance_of", { account_id: depositAddress }))) : null;
    return judgeKeylessPoke(account, keys.keys, tx, balance);
  }, run);
  const outcomeReported = reported(outcome);
  useEffect(() => onReport("v2:keyless-poke", outcomeReported), [outcomeReported, onReport]);
  return (
    <CheckCard
      claim="A stranger's poke, a rescue from a keyless vault"
      outcome={outcome}
      rpcUrl={rpcUrl}
      requests={[calls.account(vault), calls.keys(vault), calls.tx(txHash, poker)]}
      links={[
        { label: "The poke", href: nearblocksTx(txHash, "testnet") },
        { label: "The vault's last key deleted", href: nearblocksTx(keyDeletedTx, "testnet") },
        { label: "OutLayer's record", href: `${OUTLAYER_API}/attestations/by-request/${KEYLESS_POKE.requestId}` },
      ]}
    />
  );
}

/** I9: the keyless v3 vault paid a stranger's poke inside the verifier, read live from a testnet archival node. */
function V3KeylessPokeCheck({ run, onReport }: { run: number; onReport: Report }) {
  const rpcUrl = DEPLOYMENTS.find((x) => x.network === "testnet")!.archivalRpcUrl;
  const P = V3_KEYLESS_POKE;
  const outcome = useCheck(async () => {
    const [account, keys, intents, intentsKeys, tx, deletedTx] = await Promise.all([
      rpc<AccountView>(rpcUrl, calls.account(P.vault)),
      rpc<Keys>(rpcUrl, calls.keys(P.vault)),
      rpc<AccountView>(rpcUrl, calls.account(P.intents)),
      rpc<Keys>(rpcUrl, calls.keys(P.intents)),
      rpc<PokeTx & { transaction_outcome?: { block_hash?: string } }>(rpcUrl, calls.tx(P.txHash, P.poker)),
      rpc<KeyDeletionTx>(rpcUrl, calls.tx(P.keyDeletedTx, P.vault)),
    ]);
    const height = async (hash?: string) => (hash ? (await rpc<{ header?: { height?: number } }>(rpcUrl, calls.block(hash))).header?.height ?? null : null);
    const [deletedAt, pokedAt] = await Promise.all([height(deletedTx.transaction_outcome?.block_hash), height(tx.transaction_outcome?.block_hash)]);
    const rescue = tx.receipts_outcome
      ?.flatMap((o) => (o.outcome?.executor_id === P.vault ? (o.outcome.logs ?? []) : []))
      .find((line) => line.includes('"event":"rescue"'));
    const depositAddress = rescue ? (JSON.parse(rescue.slice("EVENT_JSON:".length)) as { data: { deposit_address?: string }[] }).data[0]?.deposit_address : undefined;
    const held = depositAddress ? viewResult<string>(await rpc<ViewAnswer>(rpcUrl, calls.view(P.intents, "mt_balance_of", { account_id: depositAddress, token_id: P.asset }))) : null;
    return judgeV3KeylessPoke(account, keys.keys, { ...intents, keys: intentsKeys.keys }, tx, held, { tx: deletedTx, height: deletedAt, pokeHeight: pokedAt });
  }, run);
  const outcomeReported = reported(outcome);
  useEffect(() => onReport("v3:keyless-poke", outcomeReported), [outcomeReported, onReport]);
  return (
    <CheckCard
      claim="A stranger's poke, paid inside NEAR Intents by a keyless vault"
      outcome={outcome}
      rpcUrl={rpcUrl}
      requests={[calls.account(P.vault), calls.keys(P.vault), calls.account(P.intents), calls.keys(P.intents), calls.tx(P.txHash, P.poker), calls.tx(P.keyDeletedTx, P.vault)]}
      links={[
        { label: "The poke", href: nearblocksTx(P.txHash, "testnet") },
        { label: "The vault's last key deleted", href: nearblocksTx(P.keyDeletedTx, "testnet") },
        { label: "The verifier copy's key deleted", href: nearblocksTx(P.intentsKeyDeletedTx, "testnet") },
        { label: "OutLayer's record", href: `${OUTLAYER_API}/attestations/by-request/${P.requestId}` },
      ]}
    />
  );
}

/** The v3 payout path on mainnet: three transactions from an archival node, 1Click's status and Hyperliquid's ledger, all live. */
function MainnetSettlementCheck({ run, onReport }: { run: number; onReport: Report }) {
  const rpcUrl = DEPLOYMENTS.find((x) => x.network === "mainnet")!.archivalRpcUrl;
  const S = MAINNET_SETTLEMENT;
  const txCalls = [S.registerTx, S.fundTx, S.payTx].map((hash) => calls.tx(hash, S.account));
  const statusUrl = `https://1click.chaindefuser.com/v0/status?depositAddress=${S.depositAddress}`;
  const outcome = useCheck(async () => {
    const [txs, status, ledger] = await Promise.all([
      Promise.all(txCalls.map((call) => rpc<PokeTx>(rpcUrl, call))),
      fetch(statusUrl, { signal: AbortSignal.timeout(20_000) }).then(async (r) => {
        if (!r.ok) throw new Error(`1Click answered ${r.status}.`);
        return (await r.json()) as OneClickStatus;
      }),
      fetch("https://api.hyperliquid.xyz/info", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ type: "userNonFundingLedgerUpdates", user: S.hlAddress, startTime: S.hlTime - 60_000, endTime: S.hlTime + 60_000 }),
        signal: AbortSignal.timeout(20_000),
      }).then(async (r) => {
        if (!r.ok) throw new Error(`Hyperliquid answered ${r.status}.`);
        return (await r.json()) as LedgerUpdate[];
      }),
    ]);
    return judgeMainnetSettlement(txs, status, ledger);
  }, run);
  const outcomeReported = reported(outcome);
  useEffect(() => onReport("v3:mainnet-settlement", outcomeReported), [outcomeReported, onReport]);
  return (
    <CheckCard
      claim="1Click settles the payout path on mainnet"
      outcome={outcome}
      rpcUrl={rpcUrl}
      requests={txCalls}
      links={[
        { label: "1. Register on USDC", href: nearblocksTx(S.registerTx, "mainnet") },
        { label: "2. 3 USDC into intents.near", href: nearblocksTx(S.fundTx, "mainnet") },
        { label: "3. The mt_transfer payment", href: nearblocksTx(S.payTx, "mainnet") },
        { label: "1Click's status", href: statusUrl },
        { label: "The credit on Hyperliquid", href: `https://app.hyperliquid.xyz/explorer/tx/${S.hlCredit}` },
      ]}
    />
  );
}

/** v2-beta: the pinned program, its attested run, OutLayer's keys and the vault's pin. */
function V2BetaChecks({ run, onReport }: { run: number; onReport: Report }) {
  const rpcUrl = DEPLOYMENTS.find((x) => x.network === "testnet")!.rpcUrl;
  const bytes = useCheck(async () => {
    const response = await fetch(V2_PROGRAM.url, { signal: AbortSignal.timeout(30_000) });
    if (!response.ok) throw new Error(`FastFS answered ${response.status}.`);
    const body = await response.arrayBuffer();
    return judgeProgramBytes(await sha256Hex(body), body.byteLength);
  }, run);
  const attested = useCheck(async () => {
    const response = await fetch(`${OUTLAYER_API}/attestations/by-request/${ATTESTED_RUN.requestId}`, { signal: AbortSignal.timeout(20_000) });
    if (!response.ok) throw new Error(`OutLayer answered ${response.status}.`);
    return judgeAttestedRun((await response.json()) as AttestationRecord);
  }, run);
  const keys = useCheck(async () => {
    const lists = await Promise.all(OUTLAYER_ACCOUNTS.map((id) => rpc<Keys>(rpcUrl, calls.keys(id))));
    return judgeOutlayerKeys(Object.fromEntries(OUTLAYER_ACCOUNTS.map((id, i) => [id, lists[i]!.keys])));
  }, run);
  const [vault, setVault] = useState<Outcome | "not deployed">({ status: "checking" });
  useEffect(() => {
    let live = true;
    setVault({ status: "checking" });
    rpc<ViewAnswer>(rpcUrl, calls.view(V2_VAULT, "get_program")).then(
      (answer) => {
        const judged = judgeVaultProgram(viewResult<ProgramSetup | null>(answer));
        if (live) setVault(judged === "not deployed" ? judged : { status: "done", judged });
      },
      (error: unknown) => {
        if (!live) return;
        const text = `${error instanceof RpcError ? (error.reason ?? "") : ""} ${message(error)}`;
        setVault(/UNKNOWN_ACCOUNT|does not exist|CodeDoesNotExist|no contract/i.test(text) ? "not deployed" : { status: "error", message: message(error) });
      },
    );
    return () => {
      live = false;
    };
  }, [run, rpcUrl]);
  const v2 = { bytes: reported(bytes), attested: reported(attested), keys: reported(keys), vault: vault === "not deployed" ? ("nothing to check" as const) : reported(vault) };
  useEffect(() => {
    onReport("v2:bytes", v2.bytes);
    onReport("v2:attested", v2.attested);
    onReport("v2:keys", v2.keys);
    onReport("v2:vault", v2.vault);
  }, [v2.bytes, v2.attested, v2.keys, v2.vault, onReport]);
  return (
    <div className="grid gap-5 lg:grid-cols-2 [&>*]:min-w-0">
      <CheckCard claim="The program is the pinned build" outcome={bytes} rpcUrl={rpcUrl} requests={[]} links={[{ label: "The program on FastFS", href: V2_PROGRAM.url }]} />
      <CheckCard
        claim="It ran in an Intel TDX enclave"
        outcome={attested}
        rpcUrl={rpcUrl}
        requests={[]}
        links={[
          { label: "OutLayer's record", href: `${OUTLAYER_API}/attestations/by-request/${ATTESTED_RUN.requestId}` },
          { label: "The run's transaction", href: nearblocksTx(ATTESTED_RUN.txHash, "testnet") },
        ]}
      />
      <CheckCard claim="Who could still change OutLayer" outcome={keys} rpcUrl={rpcUrl} requests={OUTLAYER_ACCOUNTS.map((id) => calls.keys(id))} />
      {vault === "not deployed" ? (
        <Card className="p-5 sm:p-6">
          <h3 className="text-[18px] font-bold leading-snug text-ink">The vault pins this program</h3>
          <p className="mt-2 text-[14.5px] leading-relaxed text-body">
            {V2_VAULT} isn&apos;t deployed yet. Once it is, this card reads its <code className="font-readout text-[12.5px]">get_program</code> and checks it names this build.
          </p>
        </Card>
      ) : (
        <CheckCard claim="The vault pins this program" outcome={vault} rpcUrl={rpcUrl} requests={[calls.view(V2_VAULT, "get_program")]} links={[{ label: V2_VAULT, href: nearblocksAccount(V2_VAULT, "testnet") }]} />
      )}
      <KeylessPokeCheck run={run} onReport={onReport} />
    </div>
  );
}

/** The keeper's log, relinked here from the last link this browser saw. */
function ReceiptsCheck({ run, onReport }: { run: number; onReport: Report }) {
  const base = config.simKeeperApiUrl;
  const outcome = useCheck(async () => {
    const { judged, witness } = await checkReceipts((after) => keeper.receipts(base, after), loadWitness(base));
    if (witness) saveWitness(base, witness);
    return judged;
  }, run);
  const outcomeReported = reported(outcome);
  useEffect(() => onReport("log:receipts", outcomeReported), [outcomeReported, onReport]);
  return (
    <Card className="p-5 sm:p-6">
      <div className="flex items-start justify-between gap-4">
        <h3 className="text-[18px] font-bold leading-snug text-ink">New decisions follow from the ones seen before</h3>
        <Stamp kind={outcome.status === "done" ? outcome.judged.verdict : outcome.status} />
      </div>
      {outcome.status === "checking" ? (
        <Skeleton className="mt-3 h-16" />
      ) : outcome.status === "error" ? (
        <p className="mt-2 text-[14.5px] leading-relaxed text-body">The keeper didn&apos;t answer: {outcome.message} That says nothing either way.</p>
      ) : (
        <>
          <p className="mt-2 max-w-3xl text-[14.5px] leading-relaxed text-body">{outcome.judged.finding}</p>
          <Facts facts={outcome.judged.facts} />
        </>
      )}
      <p className="mt-3 text-[13px]">
        <ExternalLink href={`${base}/api/receipts?limit=5`}>The newest receipts</ExternalLink>
      </p>
    </Card>
  );
}

function StepRow({ step }: { step: Step }) {
  const mark = step.unavailable ? { sign: "?", label: "couldn't be checked", tone: "bg-shade text-ink" } : step.passed ? { sign: "✓", label: "passed", tone: "bg-safe text-ink" } : { sign: "✗", label: "failed", tone: "bg-danger text-paper" };
  return (
    <li className="flex gap-3 py-2.5">
      <span className={cx("mt-0.5 grid size-5 shrink-0 place-items-center rounded-full border-2 border-ink text-[11px] font-bold", mark.tone)} role="img" aria-label={mark.label}>
        {mark.sign}
      </span>
      <span className="min-w-0">
        <span className="block text-[14.5px] font-semibold text-ink">{step.name}</span>
        <span className="block break-all font-readout text-[11.5px] text-muted">{step.detail}</span>
      </span>
    </li>
  );
}

type AiState =
  | { status: "loading" }
  | { status: "none"; reason: string }
  | { status: "error"; message: string }
  | { status: "ready"; proved: ProvedRecord; offline: OfflineCheck; ledger: Step | null; live: LiveCheck | null };

/** The verdict for the AI sentence: failed on any failed step, proven only once every step passed. */
function answerVerdict(state: AiState): Reported {
  if (state.status === "loading") return "checking";
  if (state.status === "none") return "nothing to check";
  if (state.status === "error") return "error";
  const offline = [...state.offline.steps, ...(state.ledger ? [state.ledger] : [])];
  if (offline.some((s) => !s.passed)) return "failed";
  if (state.ledger === null || state.live === null) return "checking";
  return { proven: "proven", rotated: "trusted", unavailable: "error", failed: "failed" }[state.live.outcome] as Reported;
}

/** The model's sentence on the ledger, checked from the bytes the keeper kept and NEAR AI's live hardware report. */
function AnswerCheck({ run, onReport }: { run: number; onReport: Report }) {
  const params = useSearchParams();
  const recordId = params.get("record");
  const user = params.get("user") ?? DEMO_USER;
  const base = keeperUrlFor(config, user);
  const [state, setState] = useState<AiState>({ status: "loading" });
  const [attestation, setAttestation] = useState<AttestationResponse | "unreachable" | null>(null);

  useEffect(() => {
    let live = true;
    setState({ status: "loading" });
    setAttestation(null);
    keeper.attestation(base).then(
      (a) => live && setAttestation(a),
      () => live && setAttestation("unreachable"),
    );
    (async () => {
      let proved: ProvedRecord;
      try {
        proved = await keeper.proof(base, recordId ?? "latest", recordId ? undefined : user);
      } catch (error) {
        if (!live) return;
        if (error instanceof KeeperError && error.status === 404) {
          setState({
            status: "none",
            reason: recordId
              ? "This record has only the facts the keeper wrote from it, with no model words, so there's no signature to check."
              : "No signed answer is kept yet. The keeper keeps one with each rescue a model explains.",
          });
        } else setState({ status: "error", message: message(error) });
        return;
      }
      const offline = checkProofOffline(proved, recordId ?? undefined);
      if (!live) return;
      setState({ status: "ready", proved, offline, ledger: null, live: null });
      const [ledger, liveCheck] = await Promise.all([
        keeper.audit(base, proved.record.user, 200).then(
          (records) => ledgerShows(records, proved),
          (): Step => ({ name: "The ledger shows the same words", passed: false, unavailable: true, detail: "the ledger didn't answer" }),
        ),
        offline.signer === null
          ? Promise.resolve<LiveCheck>({ outcome: "failed", nodes: 0, steps: [] })
          : checkKeyLive({ signer: offline.signer, model: proved.proof.model, nonce: randomNonce(), intel: () => loadIntel(), now: () => new Date() }),
      ]);
      if (live) setState({ status: "ready", proved, offline, ledger, live: liveCheck });
    })().catch((error: unknown) => {
      if (live) setState({ status: "error", message: message(error) });
    });
    return () => {
      live = false;
    };
  }, [base, recordId, user, run]);

  const verdict = answerVerdict(state);
  const gpu: Reported =
    attestation === null ? "checking" : attestation === "unreachable" || attestation.status === "not available" ? "error" : attestation.status === "verified" ? "trusted" : "failed";

  useEffect(() => {
    onReport("ai:answer", verdict);
    onReport("ai:gpu", gpu);
  }, [verdict, gpu, onReport]);

  const now = Date.now();
  const stamp = (r: Reported): StampKind => (r === "nothing to check" ? "error" : r);
  const checks = attestation !== null && attestation !== "unreachable" ? attestation.checks : [];

  return (
    <div className="grid gap-5 lg:grid-cols-[1.35fr_1fr] [&>*]:min-w-0">
      <Card className="p-5 sm:p-6">
        <div className="flex items-start justify-between gap-4">
          <h3 className="text-[18px] font-bold leading-snug text-ink">The AI&apos;s sentence came from a verified enclave</h3>
          <Stamp kind={stamp(verdict)} />
        </div>
        {state.status === "loading" ? (
          <div className="mt-3 space-y-2" aria-hidden>
            <Skeleton className="h-4 w-11/12" />
            <Skeleton className="h-4 w-3/4" />
            <Skeleton className="h-24 w-full" />
          </div>
        ) : state.status === "none" ? (
          <p className="mt-2 text-[14.5px] leading-relaxed text-body">{state.reason}</p>
        ) : state.status === "error" ? (
          <p className="mt-2 text-[14.5px] leading-relaxed text-body">The keeper didn&apos;t answer: {state.message}</p>
        ) : (
          <AnswerBody state={state} now={now} />
        )}
      </Card>

      <Card className="p-5 sm:p-6">
        <div className="flex items-start justify-between gap-4">
          <h3 className="text-[18px] font-bold leading-snug text-ink">NVIDIA vouched for the GPUs</h3>
          <Stamp kind={stamp(gpu)} />
        </div>
        <p className="mt-2 text-[14.5px] leading-relaxed text-body">
          NVIDIA&apos;s attestation service doesn&apos;t take requests from browsers, so this card is the one that comes from the keeper: it checks NEAR AI&apos;s whole report through
          NVIDIA and Intel
          {attestation !== null && attestation !== "unreachable" && attestation.checkedAt ? `, last ${timeAgo(attestation.checkedAt, now)}` : ""}. Run the same check yourself
          with <code className="font-readout text-[12.5px]">pnpm --filter keeper attest</code>.
        </p>
        {checks.length > 0 ? (
          <ul className="mt-2 divide-y-2 divide-ink/10">
            {checks.map((check) => (
              <StepRow key={check.name} step={{ name: `${check.name.charAt(0).toUpperCase()}${check.name.slice(1)}`, passed: check.passed, detail: check.detail ?? "" }} />
            ))}
          </ul>
        ) : null}
      </Card>
    </div>
  );
}

function AnswerBody({ state, now }: { state: Extract<AiState, { status: "ready" }>; now: number }) {
  const { proved, offline, ledger, live } = state;
  const explanation = proved.record.explanation ?? "";
  const words = offline.words && explanation.endsWith(offline.words) ? offline.words : null;
  const facts = words ? explanation.slice(0, explanation.length - words.length) : explanation;
  return (
    <>
      <blockquote className="mt-3 border-l-[3px] border-rescue pl-3 text-[15px] leading-relaxed text-ink">
        {facts}
        {words ? <mark className="rounded-sm bg-sun/60 px-0.5 text-ink [box-decoration-break:clone]">{words}</mark> : null}
      </blockquote>
      <p className="mt-2 text-[12.5px] text-muted">
        Plain: written by the keeper from the record. <mark className="rounded-sm bg-sun/60 px-0.5 text-ink">Highlighted</mark>: the model&apos;s words, as it signed them.{" "}
        <Link href={pageHref("/history", proved.record.user)} className="underline decoration-line-strong underline-offset-2 hover:text-ink">
          {proved.record.kind.replace("RESCUE_", "").toLowerCase()} for {proved.record.user}, {timeAgo(proved.record.at, now)}
        </Link>
      </p>

      <Disclosure summary="Everything the model was told">
        <pre className="mt-2 overflow-x-auto rounded-md border-2 border-ink/15 bg-paper px-3 py-2.5 font-mono text-[11.5px] leading-relaxed text-ink-2">{JSON.stringify(offline.facts, null, 2)}</pre>
        <p className="mt-1.5 text-[12.5px] text-muted">Numbers and plain facts only: no account, address or deposit detail leaves the keeper.</p>
      </Disclosure>

      <p className="mt-5 font-readout text-[11px] uppercase tracking-[0.08em] text-muted">From the kept bytes and the public ledger, in this browser</p>
      <ul className="divide-y-2 divide-ink/10">
        {offline.steps.map((step) => (
          <StepRow key={step.name} step={step} />
        ))}
        {ledger ? <StepRow step={ledger} /> : null}
      </ul>

      <p className="mt-4 font-readout text-[11px] uppercase tracking-[0.08em] text-muted">Live from NEAR AI Cloud and Intel, with a nonce made here</p>
      {live === null ? (
        <p className="flex items-center gap-2 py-2.5 text-[13.5px] text-muted">
          <span className="size-2 animate-pulse rounded-full bg-sea" aria-hidden />
          Fetching the hardware report and Intel&apos;s certificates…
        </p>
      ) : (
        <>
          <ul className="divide-y-2 divide-ink/10">
            {live.steps.map((step) => (
              <StepRow key={step.name} step={step} />
            ))}
          </ul>
          {live.outcome === "rotated" ? (
            <p className="mt-1 text-[13px] leading-relaxed text-body">
              NEAR AI rotates its signing keys. The keeper checked this one against a fully verified report when it kept the answer, {timeAgo(proved.proof.verifiedAt, now)}.
            </p>
          ) : live.outcome === "unavailable" ? (
            <p className="mt-1 text-[13px] leading-relaxed text-body">A service didn&apos;t answer, which says nothing either way. Run the checks again in a moment.</p>
          ) : null}
        </>
      )}
    </>
  );
}

const TRUSTED_ANYWAY = [
  "The keeper's code runs on Cloudflare, not in an enclave. You trust it to watch your account and size rescues on time. You don't trust it with money: its key can only call rescue, and the vault refuses any rescue your policy doesn't allow.",
  "NEAR AI's attestation proves the hardware and the signing key, not which model weights run: the report doesn't pin the enclave's software to a known build, and the model name is signed by the enclave's key, not by the hardware.",
  "The hosted demo watches a pretend position and settles pretend rescues. Its ETH prices and 1Click quotes are real ones.",
  "Hyperliquid reports health and 1Click delivers the money. Lifeline checks 1Click's signed quote on chain, but can't make either service answer.",
];

/** Every claim that can be settled without asking Lifeline, settled in the browser. */
export function VerifyView() {
  const [run, setRun] = useState(0);
  const [states, setStates] = useState<Record<string, Reported>>({});
  const onReport = useCallback<Report>((key, state) => {
    setStates((current) => (current[key] === state ? current : { ...current, [key]: state }));
  }, []);
  const values = Object.values(states);
  const expected = DEPLOYMENTS.reduce((n, d) => n + (d.refusal ? 5 : 4), 0) + 13;
  const counted = expected - values.filter((v) => v === "nothing to check").length;
  const count = (v: Reported) => values.filter((s) => s === v).length;
  const pending = expected - values.length + count("checking");
  const checking = pending > 0;

  return (
    <>
      <PageHeader
        eyebrow="Don't take our word for it"
        title="Check it yourself"
        aside={
          <Button variant="primary" size="lg" busy={checking && run > 0} onClick={() => setRun((n) => n + 1)}>
            Run every check again
          </Button>
        }
      >
        Every check but one runs in your browser: it asks a public NEAR node, NEAR AI Cloud and Intel&apos;s certificates directly and judges the answer on this page. Each chain
        check shows its request, so you can run it again without us. <strong className="text-ink">Proven</strong> means the chain or the hardware says so.{" "}
        <strong className="text-ink">Trusted</strong> means it&apos;s true only because we say so today, and says what would change that.
      </PageHeader>

      <p className="mb-10 flex flex-wrap items-center gap-x-5 gap-y-2 font-readout text-[13px] text-ink-2" aria-live="polite">
        <span>
          <span className="text-[22px] font-semibold text-safe-ink">{count("proven")}</span> proven
        </span>
        <span>
          <span className="text-[22px] font-semibold text-warn-ink">{count("trusted")}</span> trusted
        </span>
        <span>
          <span className="text-[22px] font-semibold text-danger-ink">{count("failed")}</span> failed
        </span>
        {count("error") > 0 ? (
          <span>
            <span className="text-[22px] font-semibold text-muted">{count("error")}</span> no answer
          </span>
        ) : null}
        <span className="text-muted">{checking ? `checking ${pending} more…` : `all ${counted} checked ${run > 0 ? "again " : ""}just now`}</span>
      </p>

      {DEPLOYMENTS.map((d) => (
        <section key={d.network} className="mb-14" aria-labelledby={`chain-${d.network}`}>
          <div className="mb-5 flex flex-wrap items-baseline justify-between gap-2">
            <h2 id={`chain-${d.network}`} className="text-[clamp(28px,3.4vw,44px)] font-extrabold uppercase leading-none text-ink [font-variation-settings:'wdth'_70]">
              The vault and keeper, on NEAR {d.network}
            </h2>
            <span className="text-[13px] text-muted">{d.network === "mainnet" ? "Live since 14 November 2026, with its first rescue done and five attacks refused." : "The attack lab runs here."}</span>
          </div>
          <DeploymentChecks d={d} run={run} onReport={onReport} />
        </section>
      ))}

      <section id="refusals" className="mb-14 scroll-mt-28" aria-labelledby="refusal-lab-title">
        <div className="mb-5 flex flex-wrap items-baseline justify-between gap-2">
          <h2 id="refusal-lab-title" className="text-[clamp(28px,3.4vw,44px)] font-extrabold uppercase leading-none text-ink [font-variation-settings:'wdth'_70]">
            Mainnet refusal lab
          </h2>
          <span className="text-[13px] text-muted">30 November 2026: five attacks with the keeper&apos;s own key, all refused, no USDC moved.</span>
        </div>
        <p className="mb-5 max-w-3xl text-[14.5px] leading-relaxed text-body">
          A stolen keeper key could send each of these rescue calls: a wrong recipient, an amount over the cap, an already-paid deposit address, a rewritten quote and a replayed one. The vault refused all five on chain, and this card checks each transaction live from an archival node.
        </p>
        <MainnetRefusalsCheck run={run} onReport={onReport} />
      </section>

      <section id="keyless" className="mb-14 scroll-mt-28" aria-labelledby="keyless-title">
        <div className="mb-5 flex flex-wrap items-baseline justify-between gap-2">
          <h2 id="keyless-title" className="text-[clamp(28px,3.4vw,44px)] font-extrabold uppercase leading-none text-ink [font-variation-settings:'wdth'_70]">
            A keyless vault, on NEAR testnet
          </h2>
          <span className="text-[13px] text-muted">Added on 24 November 2026, separate from the vaults above.</span>
        </div>
        <KeylessCheck run={run} onReport={onReport} />
        <p className="mb-5 mt-8 text-[13px] text-muted">Added on 28 November 2026: a second keyless vault, with a keeper that can call rescue on it, and the first rescue a keyless vault has paid.</p>
        <KeylessRescueCheck run={run} onReport={onReport} />
      </section>

      <section className="mb-14" aria-labelledby="v2beta-title">
        <div className="mb-5 flex flex-wrap items-baseline justify-between gap-2">
          <h2 id="v2beta-title" className="text-[clamp(28px,3.4vw,44px)] font-extrabold uppercase leading-none text-ink [font-variation-settings:'wdth'_70]">
            v2-beta: a program in a TEE decides, on NEAR testnet
          </h2>
          <span className="text-[13px] text-muted">In progress. Anyone will be able to start a rescue check; a pinned program run through OutLayer decides; the vault checks its answer.</span>
        </div>
        <V2BetaChecks run={run} onReport={onReport} />
      </section>

      <section id="v3" className="mb-14 scroll-mt-28" aria-labelledby="v3-title">
        <div className="mb-5 flex flex-wrap items-baseline justify-between gap-2">
          <h2 id="v3-title" className="text-[clamp(28px,3.4vw,44px)] font-extrabold uppercase leading-none text-ink [font-variation-settings:'wdth'_70]">
            v3: reserves inside NEAR Intents
          </h2>
          <span className="text-[13px] text-muted">Added on 3 December 2026. The vault runs on testnet; its payout path is checked on mainnet.</span>
        </div>
        <p className="mb-5 max-w-3xl text-[14.5px] leading-relaxed text-body">
          v3 keeps every reserve inside the NEAR Intents verifier and pays a rescue with a plain mt_transfer into a 1Click deposit address. On testnet the verifier is a copy of mainnet&apos;s exact intents.near contract, since there is no testnet one. The mainnet card checks a 3 USDC payment made with the vault&apos;s mt_transfer call by a plain account, not the vault, and without the memo the vault adds.
        </p>
        <div className="grid gap-5 lg:grid-cols-2 [&>*]:min-w-0">
          <V3KeylessPokeCheck run={run} onReport={onReport} />
          <MainnetSettlementCheck run={run} onReport={onReport} />
        </div>
      </section>

      <section className="mb-14" aria-labelledby="log-title">
        <h2 id="log-title" className="mb-5 text-[clamp(28px,3.4vw,44px)] font-extrabold uppercase leading-none text-ink [font-variation-settings:'wdth'_70]">
          The demo keeper&apos;s log
        </h2>
        <ReceiptsCheck run={run} onReport={onReport} />
      </section>

      <section id="ai" className="mb-14 scroll-mt-24" aria-labelledby="ai-title">
        <h2 id="ai-title" className="mb-5 text-[clamp(28px,3.4vw,44px)] font-extrabold uppercase leading-none text-ink [font-variation-settings:'wdth'_70]">
          The AI&apos;s words, on the ledger
        </h2>
        <AnswerCheck run={run} onReport={onReport} />
      </section>

      <section aria-labelledby="trusted-title">
        <Notice tone="warn" title={<span id="trusted-title">What you still take on trust</span>}>
          <ul className="mt-1 list-disc space-y-1.5 pl-5">
            {TRUSTED_ANYWAY.map((line) => (
              <li key={line}>{line}</li>
            ))}
          </ul>
        </Notice>
      </section>
    </>
  );
}
