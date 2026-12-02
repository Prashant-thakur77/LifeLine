import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { AMOUNT, INTENTS, MAX_AMOUNT, NEVER, PERPS_USDC, USDC_ASSET, intoIntents, mtTransfer, quoteProblems, quoteRequest, readSettings } from "../src/settlement";

const HL = "0x1311b80F726cfA860b948037b455882713908De0";
const ENV = { SETTLEMENT_NEAR_ACCOUNT: "someone.near", SETTLEMENT_NEAR_PRIVATE_KEY: "ed25519:fake", HL_MAINNET_ADDRESS: HL };
const DEPOSIT = "78b5b0e911904274d011a9a90f181da62fc56368c4a1f05448ed43e2cddd2749";
/** 1Click's live answer on 2 December 2026 to a dry INTENTS quote: 3 NEAR USDC to HL perps, refunding lifeline-hq.near. */
const dry = () => JSON.parse(readFileSync(new URL("./fixtures/settlement-dry-quote.json", import.meta.url), "utf8"));
const sentFor = (raw: { quoteRequest: { deadline: string } }) => quoteRequest({ account: "lifeline-hq.near", hlAddress: HL, amount: AMOUNT, dry: true, nowMs: Date.parse(raw.quoteRequest.deadline) - 600_000 });

describe("readSettings", () => {
  it("checks without a key, and spends only with --send", () => {
    expect(readSettings(["check"], ENV)).toEqual({ step: "check", send: false, account: "someone.near", key: null, hlAddress: HL });
    expect(readSettings(["pay", "--send"], ENV)).toMatchObject({ step: "pay", send: true, key: "ed25519:fake" });
    expect(readSettings(["fund", "--send"], ENV)).toMatchObject({ step: "fund", send: true });
  });

  it("refuses a bare run, a spend without --send, or check with it", () => {
    for (const argv of [[], ["pay"], ["fund"], ["check", "--send"], ["pay", "--yes"], ["withdraw", "--send"]]) expect(() => readSettings(argv, ENV)).toThrow(/usage/);
  });

  it("never uses the mainnet vault or keeper, or a testnet account", () => {
    for (const account of NEVER) expect(() => readSettings(["check"], { ...ENV, SETTLEMENT_NEAR_ACCOUNT: account })).toThrow(/never used/);
    expect(() => readSettings(["check"], { ...ENV, SETTLEMENT_NEAR_ACCOUNT: "alice.testnet" })).toThrow(/plain mainnet account/);
    expect(() => readSettings(["check"], { ...ENV, SETTLEMENT_NEAR_ACCOUNT: "" })).toThrow(/plain mainnet account/);
    expect(readSettings(["check"], { ...ENV, SETTLEMENT_NEAR_ACCOUNT: DEPOSIT }).account).toBe(DEPOSIT);
  });

  it("needs the Hyperliquid address, and the key to spend", () => {
    expect(() => readSettings(["check"], { ...ENV, HL_MAINNET_ADDRESS: "" })).toThrow(/HL_MAINNET_ADDRESS/);
    expect(() => readSettings(["pay", "--send"], { ...ENV, SETTLEMENT_NEAR_ACCOUNT: "no-such-account-for-tests.near", SETTLEMENT_NEAR_PRIVATE_KEY: "" })).toThrow(/SETTLEMENT_NEAR_PRIVATE_KEY/);
  });
});

describe("the quote", () => {
  it("asks as the program asks for a v3 rescue: INTENTS in and refund, perps USDC out", () => {
    const q = quoteRequest({ account: "someone.near", hlAddress: HL, amount: AMOUNT, dry: false, nowMs: 0 });
    expect(q).toEqual({
      dry: false, swapType: "EXACT_INPUT", slippageTolerance: 100, originAsset: USDC_ASSET, depositType: "INTENTS", destinationAsset: PERPS_USDC,
      amount: "3000000", refundTo: "someone.near", refundType: "INTENTS", recipient: HL, recipientType: "DESTINATION_CHAIN", deadline: "1970-01-01T00:10:00.000Z",
    });
  });

  it("passes 1Click's own signed INTENTS quote but for the deposit address a dry quote doesn't have", () => {
    const raw = dry();
    expect(quoteProblems(raw, sentFor(raw))).toEqual(["it has no fresh NEAR deposit address"]);
  });

  it("refuses a quote whose signed fields were changed, or that answers a different request", () => {
    const raw = dry();
    raw.quote.minAmountOut = "999999999";
    expect(quoteProblems(raw, sentFor(raw))).toContain("it isn't signed by 1Click's key");
    const other = dry();
    expect(quoteProblems(other, { ...sentFor(other), refundTo: "someone-else.near" })).toContain("its request's refundTo isn't what was sent");
    expect(quoteProblems(other, { ...sentFor(other), recipient: "0x2222222222222222222222222222222222222222" })).toContain("its request's recipient isn't what was sent");
    expect(quoteProblems(other, { ...sentFor(other), amount: "6000000" })).toEqual(expect.arrayContaining(["it takes 3000000, not 6000000", "it spends 6000000, over the 5 USDC limit"]));
  });

  it("refuses a quote that delivers too little", () => {
    const raw = dry();
    expect(quoteProblems(raw, sentFor(raw), 300_000_000n)).toContain(`it promises at least ${raw.quote.minAmountOut}, under the 300000000 required`);
  });
});

describe("the payments", () => {
  it("pays as the v3 vault does: mt_transfer on the verifier, 1 yoctoNEAR, no approval, no memo", () => {
    expect(mtTransfer(DEPOSIT, AMOUNT)).toEqual({ method: "mt_transfer", args: { receiver_id: DEPOSIT, token_id: USDC_ASSET, amount: "3000000", approval: null, memo: null }, depositYocto: 1n, gasTgas: 20 });
  });

  it("refuses to pay anything but a deposit address, or more than 5 USDC", () => {
    expect(() => mtTransfer("vault.lifeline-hq.near", AMOUNT)).toThrow(/deposit address/);
    expect(() => mtTransfer(DEPOSIT, (MAX_AMOUNT + 1n).toString())).toThrow(/refusing/);
    expect(() => mtTransfer(DEPOSIT, "0")).toThrow(/refusing/);
  });

  it("funds the intents balance as a wallet does, at most 5 USDC", () => {
    expect(intoIntents(AMOUNT)).toEqual({ method: "ft_transfer_call", args: { receiver_id: INTENTS, amount: "3000000", msg: "" }, depositYocto: 1n, gasTgas: 100 });
    expect(() => intoIntents("5000001")).toThrow(/refusing/);
  });
});
