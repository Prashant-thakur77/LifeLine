import Link from "next/link";
import { REAL_PROOFS } from "../lib/proofs";

const external = (href: string) => /^https?:\/\//.test(href);

/** The four real, on-chain proofs, above the simulated demo, so the first thing a visitor sees is real. */
export function RealOnChain() {
  return (
    <section aria-labelledby="real-title" className="mt-10 sm:mt-12">
      <div className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
        <h2 id="real-title" className="flex items-center gap-2.5 text-[15px] font-bold uppercase tracking-[0.08em] text-ink">
          <span className="size-2.5 rounded-full bg-safe ring-2 ring-ink" aria-hidden />
          Real, on chain
        </h2>
        <Link href="/verify" className="text-[13.5px] font-semibold text-ink underline decoration-2 underline-offset-4 hover:decoration-rescue">
          Check all of it yourself&nbsp;→
        </Link>
      </div>
      <ul className="mt-3 grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-4">
        {REAL_PROOFS.map((p) => (
          <li key={p.title} className="flex min-w-0 flex-col rounded-xl border-2 border-ink bg-card p-4">
            <p className="flex items-center gap-2 font-readout text-[10.5px] uppercase tracking-[0.08em] text-ink">
              <span className={p.network === "Mainnet" ? "rounded-sm bg-safe px-1.5 py-0.5" : "rounded-sm bg-sea-light px-1.5 py-0.5"}>{p.network}</span>
              <span className="text-muted">{p.date}</span>
            </p>
            <h3 className="mt-2.5 text-[16px] font-bold leading-snug text-ink">{p.title}</h3>
            <p className="mt-1.5 flex-1 text-[13.5px] leading-relaxed text-body">{p.fact}</p>
            <p className="mt-3 flex flex-wrap gap-x-4 gap-y-1 text-[13px] font-semibold">
              {[p.chain, p.check].map((l) =>
                external(l.href) ? (
                  <a key={l.label} href={l.href} target="_blank" rel="noreferrer" className="text-ink underline decoration-2 underline-offset-4 hover:decoration-rescue">
                    {l.label}&nbsp;↗
                  </a>
                ) : (
                  <Link key={l.label} href={l.href} className="text-ink underline decoration-2 underline-offset-4 hover:decoration-rescue">
                    {l.label}&nbsp;→
                  </Link>
                ),
              )}
            </p>
          </li>
        ))}
      </ul>
    </section>
  );
}
