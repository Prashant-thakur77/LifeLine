/**
 * The latest edition: what each recent release shipped, what it means for the people who use
 * Lifeline, and where to check it. Every published edition is a release in CHANGELOG.md (a test
 * holds the two together). An edition with `published: false` is written but not shown anywhere
 * until it is approved: flipping the flag is the whole change.
 */

export type Audience = "Traders" | "Builders and agents" | "Anyone checking";

export type Edition = {
  /** The release tag in CHANGELOG.md. */
  tag: string;
  /** UTC, as in CHANGELOG.md. */
  date: string;
  published: boolean;
  /** Where it runs, said plainly. */
  where: "Mainnet" | "Testnet" | "Site";
  headline: string;
  shipped: string[];
  means: { who: Audience; text: string }[];
  /** What it isn't, so nobody reads more into it. */
  caveat: string;
  proof: { label: string; href: string }[];
};

const REPO = "https://github.com/Prashant-thakur77/LifeLine";

export const EDITIONS: Edition[] = [
  {
    tag: "v1.16.0",
    date: "2026-12-03",
    published: true,
    where: "Testnet",
    headline: "Reserves held inside NEAR Intents, and the payout path checked on mainnet",
    shipped: [
      "v3 reserves live inside intents.near (on testnet, a copy of mainnet's exact intents.near contract), in USDC or wNEAR.",
      "The payout path, a plain mt_transfer into a 1Click INTENTS deposit address, is proven on mainnet: 3 USDC in, 2.683794 USDC landed on Hyperliquid (research/mainnet/SETTLEMENT.md).",
      "The testnet v3 vault has no keys left, and a poke from an account with no role made it pay a rescue inside the verifier. Since then the verifier copy under it has no keys either. A leftover too small to rescue with is passed over for the next asset in your order.",
    ],
    means: [
      { who: "Traders", text: "On testnet today, and on mainnet once the v3 vault is deployed there: your reserve can sit inside NEAR Intents, funded from any chain, in wNEAR as well as USDC, and a rescue pays out from there." },
      { who: "Builders and agents", text: "Deposits and withdrawals are standard NEP-245 transfers, and poke(user) still needs no key, so any Intents wallet or bot can work with a reserve." },
      { who: "Anyone checking", text: "Both runs are read live on the verify page: the keyless testnet rescue with its enclave proof, and the mainnet payment with 1Click's status and Hyperliquid's own ledger." },
    ],
    caveat: "The v3 vault runs on testnet with test tokens and the team's stand-in quote key. On mainnet only the payout path was checked, by a plain account rather than the vault, without the memo the vault adds. The mainnet vault is unchanged.",
    proof: [
      { label: "Check it on the verify page", href: "/verify#v3" },
      { label: "The mainnet payment", href: `${REPO}/blob/main/research/mainnet/SETTLEMENT.md` },
      { label: "Every testnet transaction", href: `${REPO}/blob/main/research/v3/RESULTS.md` },
      { label: "Release v1.16.0", href: `${REPO}/releases/tag/v1.16.0` },
    ],
  },
  {
    tag: "v1.15.0",
    date: "2026-12-02",
    published: true,
    where: "Testnet",
    headline: "A stranger's poke rescued a position from a vault with no keys",
    shipped: [
      "The v2-beta vault pins one health-check program, and its last key is deleted: nobody, us included, can change it or take money out of it.",
      "An account with no role in the vault poked it. OutLayer ran the program in an Intel TDX enclave, and the proof checks out: PROVEN.",
      "The vault re-read the answer and ran every rule itself before it paid 3 test USDC toward the Hyperliquid account.",
    ],
    means: [
      { who: "Traders", text: "A rescue no longer waits on our keeper being online. Anyone can trigger it, and your caps and cooldown still hold." },
      { who: "Builders and agents", text: "poke(user) is a public call that refunds the poker. A bot or an AI agent can keep a position safe without holding any key." },
      { who: "Anyone checking", text: "The enclave proof re-checks offline, and every transaction is listed. Nothing here needs our word." },
    ],
    caveat: "Testnet, with test USDC and the team's stand-in quote key. The trigger was set above the test account's health on purpose. Mainnet is unchanged.",
    proof: [
      { label: "Check it on the verify page", href: "/verify#keyless" },
      { label: "Every transaction", href: `${REPO}/blob/main/research/v2/KEYLESS-POKE.md` },
      { label: "Release v1.15.0", href: `${REPO}/releases/tag/v1.15.0` },
    ],
  },
  {
    tag: "v1.14.0",
    date: "2026-11-30",
    published: true,
    where: "Mainnet",
    headline: "Five attacks on the mainnet vault, all refused",
    shipped: [
      "The mainnet keeper's own key sent five bad rescues: a wrong recipient, too much, a deposit address already paid, a rewritten quote and a replayed one.",
      "The vault refused each one on chain. No USDC moved and the reserve didn't change.",
    ],
    means: [
      { who: "Traders", text: "Even our own keeper key, if stolen, can't send your reserve anywhere but your own Hyperliquid account, within your caps." },
      { who: "Builders and agents", text: "The refusals are named codes on chain, the same ones the attack lab returns." },
      { who: "Anyone checking", text: "All five transactions are public on NEAR mainnet; together they cost 0.001022 NEAR." },
    ],
    caveat: "Each attack was rehearsed first on a copy of the vault's mainnet state.",
    proof: [
      { label: "Try the attacks yourself", href: "/attack" },
      { label: "Every transaction", href: `${REPO}/blob/main/research/mainnet/REFUSALS.md` },
    ],
  },
  {
    tag: "v1.13.0",
    date: "2026-11-28",
    published: true,
    where: "Testnet",
    headline: "The first rescue by a vault with no keys",
    shipped: ["A keyless vault paid one 2 test USDC rescue, sent by a keeper whose only key can call rescue on it."],
    means: [
      { who: "Traders", text: "The vault holding your reserve can run with no owner key at all." },
      { who: "Anyone checking", text: "The verify page reads the vault's keys and its code from a public node." },
    ],
    caveat: "Testnet, with test USDC. Mainnet and the earlier vaults are unchanged.",
    proof: [
      { label: "Check it on the verify page", href: "/verify" },
      { label: "Every transaction", href: `${REPO}/blob/main/research/v2/RESULTS.md` },
    ],
  },
];

/** What's next, from ROADMAP.md: plans, not promises. */
export const NEXT_ON_THE_ROADMAP = [
  "The keeper watching the mainnet vault around the clock",
  "An external audit, then deleting the mainnet vault's last full-access key",
  "The v3 vault on mainnet, keyless: prepared and dry-run, waiting for approval",
];

export const publishedEditions = (all: Edition[] = EDITIONS) => all.filter((e) => e.published).sort((a, b) => (a.date === b.date ? b.tag.localeCompare(a.tag, undefined, { numeric: true }) : b.date.localeCompare(a.date)));

export const latestEdition = (all: Edition[] = EDITIONS): Edition => {
  const latest = publishedEditions(all)[0];
  if (!latest) throw new Error("no published edition");
  return latest;
};

/** "2 December 2026" */
export function editionDate(date: string): string {
  return new Date(`${date}T00:00:00Z`).toLocaleDateString("en-GB", { day: "numeric", month: "long", year: "numeric", timeZone: "UTC" });
}

/** The edition's number: its minor version, as the releases are counted. */
export const editionNumber = (tag: string) => /^v1\.(\d+)\./.exec(tag)?.[1] ?? null;
