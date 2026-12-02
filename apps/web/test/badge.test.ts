import { describe, expect, it } from "vitest";
import { BADGE_NO_ROLE, BADGE_ROLE, CHART, HOME, SWING, badgeRole, chartFor, dragAngle, heldAngle, routePath, seaDots, seaRoll, settled, swingStep, type Swing } from "../src/lib/badge";

const run = (from: Swing, rest: number, seconds: number, dt = 1 / 60) => {
  let s = from;
  for (let t = 0; t < seconds; t += dt) s = swingStep(s, rest, dt);
  return s;
};

describe("the badge's swing", () => {
  it("settles back to rest within five seconds after the hardest push", () => {
    const after = run({ angle: 0, velocity: 400 }, 0, 5);
    expect(settled(after, 0)).toBe(true);
  });

  it("overshoots once released from a tilt, as a pendulum does, and never past its limit", () => {
    let s: Swing = { angle: 30, velocity: 0 };
    let lowest = s.angle;
    for (let i = 0; i < 120; i++) {
      s = swingStep(s, 0, 1 / 60);
      lowest = Math.min(lowest, s.angle);
      expect(Math.abs(s.angle)).toBeLessThanOrEqual(SWING.maxAngle);
    }
    expect(lowest).toBeLessThan(0);
  });

  it("bounces back softly from its limit instead of sticking there", () => {
    const at = swingStep({ angle: SWING.maxAngle - 0.1, velocity: 300 }, 0, 1 / 60);
    expect(at.angle).toBe(SWING.maxAngle);
    expect(at.velocity).toBeLessThan(0);
  });

  it("stays stable with a long frame, as after a tab comes back", () => {
    const after = swingStep({ angle: 20, velocity: 0 }, 0, 5);
    expect(Math.abs(after.angle)).toBeLessThan(20);
    expect(Number.isFinite(after.velocity)).toBe(true);
  });

  it("follows the hand: straight below the pivot is 0, to the right swings it left", () => {
    const pivot = { x: 100, y: 0 };
    expect(dragAngle(pivot, { x: 100, y: 200 })).toBeCloseTo(0);
    expect(dragAngle(pivot, { x: 300, y: 200 })).toBeCloseTo(-SWING.maxAngle);
    expect(dragAngle(pivot, { x: 0, y: 100 })).toBeCloseTo(SWING.maxAngle);
    expect(dragAngle(pivot, { x: 120, y: 200 })).toBeCloseTo((-Math.atan2(20, 200) * 180) / Math.PI);
    expect(dragAngle(pivot, { x: 150, y: -50 })).toBe(-SWING.maxAngle);
  });

  it("never holds the badge past the strap's limit, wherever it was grabbed", () => {
    const pivot = { x: 100, y: 0 };
    expect(heldAngle(pivot, { x: -400, y: 50 }, 10)).toBe(SWING.maxAngle);
    expect(heldAngle(pivot, { x: 600, y: 50 }, -10)).toBe(-SWING.maxAngle);
    expect(heldAngle(pivot, { x: 100, y: 200 }, 5)).toBeCloseTo(5);
  });

  it("rolls only a degree or two at sea", () => {
    for (let t = 0; t < 30; t += 0.25) expect(Math.abs(seaRoll(t))).toBeLessThanOrEqual(2.2);
  });
});

describe("the badge's look", () => {
  it("gives every role its own title and band, and a plain crew badge before one is picked", () => {
    expect(new Set(Object.values(BADGE_ROLE).map((r) => r.band)).size).toBe(4);
    expect(badgeRole("trader").title).toBe("Perps trader");
    expect(badgeRole(null)).toBe(BADGE_NO_ROLE);
  });

  it("charts each chain as a port into NEAR and each venue as an island out of it", () => {
    const chart = chartFor({ chains: ["near", "base", "solana"], venues: ["hyperliquid", "lighter"] });
    expect(chart.ports.map((p) => p.key)).toEqual(["base", "solana"]);
    expect(chart.islands.map((i) => i.key)).toEqual(["hyperliquid", "lighter"]);
    expect(chart.routes.map((r) => r.key)).toEqual(["in-base", "in-solana", "out-hyperliquid", "out-lighter"]);
    expect(chart.routes[0]!.d.endsWith(`${HOME.x} ${HOME.y}`)).toBe(true);
  });

  it("sends margin to Hyperliquid when no venue is picked yet", () => {
    const chart = chartFor({ chains: [], venues: [] });
    expect(chart.ports).toEqual([]);
    expect(chart.islands.map((i) => i.key)).toEqual(["hyperliquid"]);
    expect(chart.routes).toHaveLength(1);
  });

  it("keeps every port, island and dot inside the chart", () => {
    const all = chartFor({ chains: ["ethereum", "solana", "base", "arbitrum", "bitcoin", "other"], venues: ["hyperliquid", "lighter", "dydx", "gmx", "aster", "drift", "cex", "other"] });
    for (const m of [...all.ports, ...all.islands, ...seaDots()]) {
      expect(m.x).toBeGreaterThan(0);
      expect(m.x).toBeLessThan(CHART.width);
      expect(m.y).toBeGreaterThan(0);
      expect(m.y).toBeLessThan(CHART.height);
    }
  });

  it("draws the sea with numbers rounded to two decimals, the same on the server and in the browser", () => {
    for (const d of seaDots()) {
      expect(Math.round(d.y * 100) / 100).toBe(d.y);
      expect(Math.round(d.r * 100) / 100).toBe(d.r);
    }
  });

  it("draws a route as one bowed curve between its ends", () => {
    expect(routePath({ x: 10, y: 50 }, { x: 110, y: 50 })).toBe("M10 50 Q60.0 34.0 110 50");
  });
});
