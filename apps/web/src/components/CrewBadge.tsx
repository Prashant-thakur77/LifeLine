"use client";

import { useEffect, useMemo, useRef, useState, type KeyboardEvent, type PointerEvent } from "react";
import { CHART, HOME, badgeRole, chartFor, dragAngle, heldAngle, seaDots, seaRoll, swingStep, type Swing } from "../lib/badge";
import { SIZE_LABEL, WANT_LABEL, type Draft, type Ticket } from "../lib/waitlist";
import { Mark } from "./Shell";
import { cx } from "./ui";

const DOTS = seaDots();

/**
 * The crew badge: it hangs from a rope lanyard, rolls a little as if at sea, and swings when you grab
 * it, drag it or press the arrow keys. Every answer fills it in and gives it a nudge. Once aboard it
 * carries the berth and turns over to show its back.
 */
/**
 * `hang` ties the rope to the header on wide screens: the badge's column starts at the header
 * line and the rope is long enough to keep the card where it was.
 */
export function CrewBadge({ draft, ticket, reduced, hang = false }: { draft: Draft; ticket: Ticket | null; reduced: boolean; hang?: boolean }) {
  const frame = useRef<HTMLDivElement>(null);
  const rig = useRef<HTMLDivElement>(null);
  const sheen = useRef<HTMLDivElement>(null);
  const swing = useRef<Swing>({ angle: 0, velocity: 0 });
  const hand = useRef<{ offset: number; last: number; at: number; speed: number } | null>(null);
  const kick = useRef<() => void>(() => {});
  const [flipped, setFlipped] = useState(false);

  // One loop draws the swing; it rests when the badge is still, off screen or the tab is hidden.
  useEffect(() => {
    const el = rig.current;
    if (!el || reduced) return;
    let raf = 0;
    let last = performance.now();
    let visible = true;
    const draw = (angle: number) => {
      el.style.transform = `rotate(${angle.toFixed(2)}deg)`;
      if (sheen.current) sheen.current.style.transform = `translateX(${(angle * 4).toFixed(1)}px)`;
    };
    const tick = (now: number) => {
      const dt = (now - last) / 1000;
      last = now;
      const rest = seaRoll(now / 1000);
      if (hand.current === null) swing.current = swingStep(swing.current, rest, dt);
      draw(swing.current.angle);
      raf = visible ? requestAnimationFrame(tick) : 0;
    };
    const start = () => {
      if (raf === 0 && visible) {
        last = performance.now();
        raf = requestAnimationFrame(tick);
      }
    };
    kick.current = start;
    const seen = new IntersectionObserver(([entry]) => {
      visible = entry?.isIntersecting ?? true;
      if (visible) start();
    });
    seen.observe(el);
    start();
    return () => {
      cancelAnimationFrame(raf);
      seen.disconnect();
      kick.current = () => {};
    };
  }, [reduced]);

  // Each new answer nudges the badge, alternately one way and the other.
  const signature = `${draft.name}|${draft.role}|${draft.venues.join()}|${draft.chains.join()}|${draft.size}|${draft.wants.join()}|${ticket?.berth ?? ""}`;
  const nudges = useRef(0);
  useEffect(() => {
    if (reduced) return;
    nudges.current += 1;
    if (nudges.current === 1) return;
    swing.current = { ...swing.current, velocity: swing.current.velocity + (nudges.current % 2 ? 26 : -26) };
    kick.current();
  }, [signature, reduced]);

  const pivot = () => {
    const box = frame.current!.getBoundingClientRect();
    return { x: box.left + box.width / 2, y: box.top };
  };
  const grab = (event: PointerEvent<HTMLDivElement>) => {
    if (reduced || event.button !== 0 || (event.target as HTMLElement).closest("button")) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    const at = dragAngle(pivot(), { x: event.clientX, y: event.clientY });
    hand.current = { offset: swing.current.angle - at, last: swing.current.angle, at: performance.now(), speed: 0 };
    kick.current();
  };
  const drag = (event: PointerEvent<HTMLDivElement>) => {
    const h = hand.current;
    if (!h) return;
    // A move with nothing pressed means the release went missing (say it happened outside the window): let go.
    if (event.buttons === 0) return release();
    const angle = heldAngle(pivot(), { x: event.clientX, y: event.clientY }, h.offset);
    const now = performance.now();
    const dt = Math.max((now - h.at) / 1000, 1 / 240);
    h.speed = 0.6 * h.speed + 0.4 * ((angle - h.last) / dt);
    h.last = angle;
    h.at = now;
    swing.current = { angle, velocity: 0 };
  };
  function release() {
    const h = hand.current;
    if (!h) return;
    swing.current = { angle: swing.current.angle, velocity: Math.max(Math.min(h.speed, 400), -400) };
    hand.current = null;
    kick.current();
  }
  // Letting go also happens when the page loses the pointer: another window, another app, a hidden tab.
  useEffect(() => {
    const letGo = () => release();
    const hidden = () => document.visibilityState === "hidden" && release();
    window.addEventListener("blur", letGo);
    document.addEventListener("visibilitychange", hidden);
    return () => {
      window.removeEventListener("blur", letGo);
      document.removeEventListener("visibilitychange", hidden);
    };
  }, []);
  const keys = (event: KeyboardEvent<HTMLDivElement>) => {
    if (reduced || (event.key !== "ArrowLeft" && event.key !== "ArrowRight")) return;
    event.preventDefault();
    swing.current = { ...swing.current, velocity: swing.current.velocity + (event.key === "ArrowLeft" ? 60 : -60) };
    kick.current();
  };

  const role = badgeRole(draft.role);
  const chart = useMemo(() => chartFor(draft), [draft]);
  const name = draft.name.trim();
  // Only once aboard, which happens in the browser: the page built ahead of time has no date to disagree with.
  const joined = ticket ? new Date().toLocaleDateString("en-GB", { day: "numeric", month: "long", year: "numeric" }) : "";
  const summary = [name || "Your name", role.title, ticket ? `berth ${ticket.berth}` : null].filter(Boolean).join(", ");

  return (
    <div ref={frame} className="relative mx-auto w-full max-w-[320px] select-none">
      <div ref={rig} className="origin-top will-change-transform">
        <Lanyard hang={hang} />
        <div
          role="group"
          tabIndex={0}
          aria-label={`Your crew badge: ${summary}.${reduced ? "" : " Drag it, or use the left and right arrow keys, to swing it."}`}
          onPointerDown={grab}
          onPointerMove={drag}
          onPointerUp={release}
          onPointerCancel={release}
          onLostPointerCapture={release}
          onKeyDown={keys}
          className={cx("relative -mt-1 [perspective:1400px]", !reduced && "cursor-grab touch-pan-y active:cursor-grabbing")}
        >
          <div className={cx("bd-flip relative", flipped && "bd-flipped")}>
            <Front draft={draft} ticket={ticket} chart={chart} sheen={sheen} hidden={flipped} />
            <Back draft={draft} ticket={ticket} joined={joined} hidden={!flipped} />
          </div>
        </div>
      </div>
      {ticket ? (
        <div className="mt-5 flex justify-center">
          <button
            type="button"
            aria-pressed={flipped}
            onClick={() => {
              setFlipped((f) => !f);
              swing.current = { ...swing.current, velocity: swing.current.velocity + 30 };
              kick.current();
            }}
            className="rounded-full border-2 border-ink bg-card px-4 py-1.5 font-readout text-[12px] uppercase tracking-[0.08em] text-ink shadow-[2px_2px_0_var(--color-ink)] hover:bg-sun"
          >
            {flipped ? "Show the front" : "Turn it over"}
          </button>
        </div>
      ) : null}
    </div>
  );
}

/** A rope strap, plaited in rescue orange and paper, with a brass carabiner at the bottom. */
function Lanyard({ hang }: { hang: boolean }) {
  return (
    <div className="relative mx-auto flex w-[34px] flex-col items-center" aria-hidden>
      <div className={cx("bd-rope relative h-[96px] w-[30px] border-x-2 border-ink sm:h-[132px]", hang && "lg:h-[150px]")}>
        <span className="absolute inset-y-0 left-1/2 flex w-[16px] -translate-x-1/2 items-center justify-center bg-paper font-readout text-[8.5px] font-bold uppercase tracking-[0.24em] text-ink [writing-mode:vertical-rl]">
          Lifeline · crew
        </span>
      </div>
      <svg viewBox="0 0 34 40" className="-mt-0.5 h-10 w-[34px]">
        <rect x="7" y="1" width="20" height="9" rx="2" fill="#0b1533" />
        <path d="M17 10 C 7 12, 7 34, 17 37 C 27 34, 27 12, 17 10 Z" fill="none" stroke="#0b1533" strokeWidth="5" />
        <path d="M17 10 C 7 12, 7 34, 17 37 C 27 34, 27 12, 17 10 Z" fill="none" stroke="#ffc93c" strokeWidth="2.4" />
        <path d="M24 16 L 24 28" stroke="#0b1533" strokeWidth="3" strokeLinecap="round" />
      </svg>
    </div>
  );
}

function Front({ draft, ticket, chart, sheen, hidden }: { draft: Draft; ticket: Ticket | null; chart: ReturnType<typeof chartFor>; sheen: React.RefObject<HTMLDivElement | null>; hidden: boolean }) {
  const role = badgeRole(draft.role);
  const name = draft.name.trim();
  const from = chart.ports.map((p) => p.label);
  const to = chart.islands.map((i) => i.label);
  return (
    <div aria-hidden={hidden || undefined} className="bd-face relative overflow-hidden rounded-[22px] border-2 border-ink bg-card shadow-[6px_7px_0_var(--color-ink)]">
      <div className="bd-band flex items-center justify-between border-b-2 border-ink px-5 pb-3 pt-5 transition-colors duration-500" style={{ background: role.band, color: role.ink }}>
        <span className="absolute left-1/2 top-2 h-[7px] w-14 -translate-x-1/2 rounded-full border-2 border-ink bg-paper" aria-hidden />
        <span className="text-[17px] font-black uppercase tracking-[0.02em] [font-variation-settings:'wdth'_72]">Lifeline crew</span>
        <Mark className={cx("size-8", ticket && "wl-spin")} />
      </div>
      <div className="px-5 pb-4 pt-4">
        <p className="min-h-[1.05em] break-words text-[clamp(30px,9vw,38px)] font-extrabold uppercase leading-[0.95] [font-variation-settings:'wdth'_70]">
          {name || <span className="text-ink/20">Your name</span>}
        </p>
        <p key={role.title} className="wl-stamp mt-1.5 text-[15px] font-semibold text-body">
          {role.title}
          {draft.size && draft.size !== "rather-not" ? <span className="text-muted"> · {SIZE_LABEL[draft.size]}</span> : null}
        </p>

        <div className="mt-4 rounded-xl border-2 border-ink bg-[#eef3ff]">
          <svg viewBox={`0 0 ${CHART.width} ${CHART.height}`} className="block h-auto w-full" aria-hidden>
            {DOTS.map((d, i) => (
              <circle key={i} cx={d.x} cy={d.y} r={d.r} fill="#8fb0ff" />
            ))}
            {chart.routes.map((r) => (
              <path key={r.key} d={r.d} pathLength={1} className="bd-route" fill="none" stroke="#0b1533" strokeWidth="1.6" strokeDasharray="0.035 0.025" />
            ))}
            {chart.ports.map((p) => (
              <g key={p.key} className="bd-pop" style={{ transformOrigin: `${p.x}px ${p.y}px` }}>
                <circle cx={p.x} cy={p.y} r="5" fill="#ffc93c" stroke="#0b1533" strokeWidth="1.6" />
              </g>
            ))}
            {chart.islands.map((p) => (
              <g key={p.key} className="bd-pop" style={{ transformOrigin: `${p.x}px ${p.y}px` }}>
                <rect x={p.x - 5} y={p.y - 5} width="10" height="10" rx="2" fill="#ff5a1f" stroke="#0b1533" strokeWidth="1.6" transform={`rotate(45 ${p.x} ${p.y})`} />
              </g>
            ))}
            <circle cx={HOME.x} cy={HOME.y} r="10" fill="#fff7ea" stroke="#0b1533" strokeWidth="2" />
            <circle cx={HOME.x} cy={HOME.y} r="10" fill="none" stroke="#ff5a1f" strokeWidth="4" strokeDasharray="7.85 7.85" />
            <circle cx={HOME.x} cy={HOME.y} r="4.2" fill="#fff7ea" stroke="#0b1533" strokeWidth="1.6" />
          </svg>
          <p className="border-t-2 border-ink px-3 py-2 font-readout text-[10.5px] leading-snug text-ink">
            {from.length ? from.join(", ") : "Any chain"} <span className="text-rescue-ink">→</span> NEAR <span className="text-rescue-ink">→</span> {to.join(", ")}
          </p>
        </div>
      </div>
      <div className="relative flex items-end justify-between border-t-2 border-dashed border-ink px-5 py-3.5">
        <span className="absolute -left-3 -top-3 size-5 rounded-full border-2 border-ink bg-paper" aria-hidden />
        <span className="absolute -right-3 -top-3 size-5 rounded-full border-2 border-ink bg-paper" aria-hidden />
        <div>
          <p className="font-readout text-[10px] uppercase tracking-[0.12em] text-muted">Berth</p>
          <p className={cx("font-readout text-[26px] leading-tight", ticket ? "wl-stamp text-rescue-ink" : "text-ink/20")}>{ticket?.berth ?? "···-···"}</p>
        </div>
        {ticket ? <span className="wl-stamp -rotate-6 rounded-sm border-2 border-safe-ink px-2 py-0.5 font-readout text-[12px] font-bold uppercase tracking-[0.1em] text-safe-ink">Aboard</span> : null}
      </div>
      <div ref={sheen} className="pointer-events-none absolute inset-y-0 -left-1/2 w-[200%] will-change-transform bg-[linear-gradient(105deg,transparent_38%,rgb(255_255_255/0.32)_47%,transparent_56%)]" aria-hidden />
    </div>
  );
}

function Back({ draft, ticket, joined, hidden }: { draft: Draft; ticket: Ticket | null; joined: string; hidden: boolean }) {
  const role = badgeRole(draft.role);
  return (
    <div aria-hidden={hidden || undefined} className="bd-face bd-back absolute inset-0 flex flex-col overflow-hidden rounded-[22px] border-2 border-ink shadow-[6px_7px_0_var(--color-ink)]" style={{ background: role.band, color: role.ink }}>
      <span className="absolute left-1/2 top-2 h-[7px] w-14 -translate-x-1/2 rounded-full border-2 border-ink bg-paper" aria-hidden />
      <div className="flex flex-1 flex-col items-center justify-center px-6 text-center">
        <Mark className="size-20" />
        <p className="mt-4 text-[26px] font-black uppercase leading-none [font-variation-settings:'wdth'_70]">Lifeline crew</p>
        {joined ? <p className="mt-2 font-readout text-[12px] uppercase tracking-[0.1em]">Aboard since {joined}</p> : null}
        {ticket ? <p className="mt-3 font-readout text-[22px]">{ticket.berth}</p> : null}
      </div>
      {draft.wants.length ? (
        <div className="border-t-2 border-ink bg-card px-5 py-3.5 text-ink">
          <p className="font-readout text-[10px] uppercase tracking-[0.12em] text-muted">Asked for</p>
          <p className="mt-1 text-[13.5px] font-semibold leading-snug">{draft.wants.map((w) => WANT_LABEL[w]).join(" · ")}</p>
        </div>
      ) : null}
    </div>
  );
}
