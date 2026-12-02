import { CHAIN_LABEL, VENUE_LABEL, type Draft } from "./waitlist";

type Role = NonNullable<Draft["role"]>;
type Chain = Draft["chains"][number];
type Venue = Draft["venues"][number];

/** What the crew badge calls each role, and the colour its band takes. */
export const BADGE_ROLE: Record<Role, { title: string; band: string; ink: string }> = {
  trader: { title: "Perps trader", band: "#ff5a1f", ink: "#0b1533" },
  builder: { title: "Builder", band: "#1d4bff", ink: "#fff7ea" },
  agent: { title: "Agent operator", band: "#7b5cff", ink: "#fff7ea" },
  partner: { title: "Partner", band: "#19c79a", ink: "#0b1533" },
};
export const BADGE_NO_ROLE = { title: "Crew", band: "#ffc93c", ink: "#0b1533" };

export const badgeRole = (role: Draft["role"]) => (role ? BADGE_ROLE[role] : BADGE_NO_ROLE);

// ---- The swing: a damped pendulum hung from the lanyard's top ----

export type Swing = { angle: number; velocity: number };
/** Stiffness and damping, per second: a heavy badge on a short strap; a hard push settles in about four seconds. */
export const SWING = { stiffness: 38, damping: 3.6, maxAngle: 42 };

/** One step of the pendulum towards `rest` degrees, `dt` seconds long. Semi-implicit Euler, so it stays stable. */
export function swingStep(s: Swing, rest: number, dt: number): Swing {
  const step = Math.min(Math.max(dt, 0), 1 / 30);
  const accel = -SWING.stiffness * (s.angle - rest) - SWING.damping * s.velocity;
  const velocity = s.velocity + accel * step;
  const next = s.angle + velocity * step;
  // At the strap's limit it bounces back softly instead of sticking there.
  if (Math.abs(next) > SWING.maxAngle) return { angle: clamp(next, -SWING.maxAngle, SWING.maxAngle), velocity: -0.3 * velocity };
  return { angle: next, velocity };
}

/** Settled when it is close to rest and nearly still, so the animation can stop. */
export const settled = (s: Swing, rest: number) => Math.abs(s.angle - rest) < 0.05 && Math.abs(s.velocity) < 0.05;

/** The angle a hand holding the badge at `point` pulls it to, about `pivot`: 0 straight down, positive to the left. */
export function dragAngle(pivot: { x: number; y: number }, point: { x: number; y: number }): number {
  const dx = point.x - pivot.x;
  const dy = Math.max(point.y - pivot.y, 1);
  return clamp((-Math.atan2(dx, dy) * 180) / Math.PI, -SWING.maxAngle, SWING.maxAngle);
}

/** Where a held badge sits: under the hand, less where it was grabbed, never past the strap's limit. */
export const heldAngle = (pivot: { x: number; y: number }, point: { x: number; y: number }, offset: number) =>
  clamp(dragAngle(pivot, point) + offset, -SWING.maxAngle, SWING.maxAngle);

/** The slow roll of a badge at sea, in degrees, when nobody is holding it. */
export const seaRoll = (seconds: number) => 1.6 * Math.sin(seconds / 1.7) + 0.6 * Math.sin(seconds / 0.9 + 1);

const clamp = (x: number, lo: number, hi: number) => Math.min(Math.max(x, lo), hi);
const round2 = (x: number) => Math.round(x * 100) / 100;

// ---- The chart on the badge: chains are ports, NEAR is home, venues are where margin lands ----

export const CHART = { width: 260, height: 112 };
export const HOME = { x: 130, y: 58 };

const PORTS: Record<Chain, { x: number; y: number }> = {
  near: HOME,
  ethereum: { x: 36, y: 22 },
  solana: { x: 28, y: 64 },
  base: { x: 62, y: 96 },
  arbitrum: { x: 84, y: 16 },
  bitcoin: { x: 18, y: 100 },
  other: { x: 92, y: 88 },
};
const ISLANDS: Record<Venue, { x: number; y: number }> = {
  hyperliquid: { x: 228, y: 40 },
  lighter: { x: 240, y: 74 },
  dydx: { x: 204, y: 16 },
  gmx: { x: 214, y: 96 },
  aster: { x: 246, y: 104 },
  drift: { x: 184, y: 92 },
  cex: { x: 196, y: 58 },
  other: { x: 248, y: 18 },
};

export type Mark = { key: string; label: string; x: number; y: number };
export type Route = { key: string; d: string };

/** A gentle curve from one point to another, bowed like a sea route. */
export function routePath(a: { x: number; y: number }, b: { x: number; y: number }): string {
  const mx = (a.x + b.x) / 2;
  const my = (a.y + b.y) / 2 - Math.max(8, Math.abs(b.x - a.x) * 0.16);
  return `M${a.x} ${a.y} Q${mx.toFixed(1)} ${my.toFixed(1)} ${b.x} ${b.y}`;
}

/**
 * The chart for a draft: a port for each chain picked, an island for each venue, and routes from
 * every port into NEAR and from NEAR out to every island. With no venue picked, margin goes to Hyperliquid.
 */
export function chartFor(draft: Pick<Draft, "chains" | "venues">): { ports: Mark[]; islands: Mark[]; routes: Route[] } {
  const ports = draft.chains.filter((c) => c !== "near").map((c) => ({ key: c, label: CHAIN_LABEL[c], ...PORTS[c] }));
  const venues = draft.venues.length > 0 ? draft.venues : (["hyperliquid"] as Venue[]);
  const islands = venues.map((v) => ({ key: v, label: VENUE_LABEL[v], ...ISLANDS[v] }));
  const routes = [...ports.map((p) => ({ key: `in-${p.key}`, d: routePath(p, HOME) })), ...islands.map((i) => ({ key: `out-${i.key}`, d: routePath(HOME, i) }))];
  return { ports, islands, routes };
}

/** The dotted sea behind the chart: a grid with a slow swell, every dot in the chart's box. */
export function seaDots(step = 10): { x: number; y: number; r: number }[] {
  const dots: { x: number; y: number; r: number }[] = [];
  for (let y = 6; y < CHART.height; y += step) {
    for (let x = 6; x < CHART.width; x += step) {
      const swell = Math.sin(x / 23 + y / 17) * 0.5 + 0.5;
      // Rounded, so the page built ahead of time and the browser draw the very same numbers.
      dots.push({ x, y: round2(y + Math.sin(x / 31) * 2), r: round2(0.8 + swell * 0.9) });
    }
  }
  return dots;
}
