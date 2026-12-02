import Link from "next/link";
import type { ReactNode } from "react";
import { NEXT_ON_THE_ROADMAP, editionDate, editionNumber, latestEdition, publishedEditions, type Edition } from "../lib/editions";

/** Server-safe: ui.tsx is a client module. */
const cx = (...parts: (string | false | null | undefined)[]) => parts.filter(Boolean).join(" ");

const WHERE_TONE: Record<Edition["where"], string> = {
  Mainnet: "bg-safe text-ink",
  Testnet: "bg-sun text-ink",
  Site: "bg-sea-light text-ink",
};

function ProofLink({ href, children, className }: { href: string; children: ReactNode; className?: string }) {
  return href.startsWith("/") ? (
    <Link href={href} className={className}>
      {children}
    </Link>
  ) : (
    <a href={href} target="_blank" rel="noreferrer noopener" className={className}>
      {children}
    </a>
  );
}

/** The newest release as a printed front page: what shipped, what it means for whom, and the proof. */
export function LatestEdition({ variant = "band", className }: { variant?: "band" | "page"; className?: string }) {
  const edition = latestEdition();
  const earlier = publishedEditions().slice(1, 3);
  const number = editionNumber(edition.tag);
  return (
    <section id="latest" aria-labelledby="edition-title" className={cx("scroll-mt-28", variant === "band" ? "mt-20 sm:mt-24" : "mb-12", className)}>
      <div className="overflow-hidden rounded-2xl border-2 border-ink bg-card shadow-[6px_6px_0_var(--color-ink)]">
        <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-1 bg-ink px-5 py-2.5 font-readout text-[11px] uppercase tracking-[0.12em] text-paper sm:px-8">
          <span>
            The latest edition{number ? ` · No. ${number}` : ""} · {edition.tag}
          </span>
          <time dateTime={edition.date}>{editionDate(edition.date)}</time>
        </div>

        <div className="grid grid-cols-1 gap-10 p-6 sm:p-10 lg:grid-cols-12">
          <div className="lg:col-span-5">
            <p className="flex flex-wrap items-center gap-2">
              <span className="rounded-md border-2 border-ink bg-rescue px-2 py-0.5 text-[12px] font-bold uppercase tracking-[0.06em] text-paper">Just shipped</span>
              <span className={cx("rounded-md border-2 border-ink px-2 py-0.5 text-[12px] font-bold uppercase tracking-[0.06em]", WHERE_TONE[edition.where])}>{edition.where}</span>
            </p>
            <h2 id="edition-title" className="mt-5 text-[clamp(34px,4.6vw,64px)] font-extrabold uppercase leading-[0.9] tracking-[-0.01em] text-ink [font-variation-settings:'wdth'_70]">
              {edition.headline}
            </h2>
            <p className="mt-5 max-w-md text-[14px] leading-relaxed text-muted">{edition.caveat}</p>
            <ul className="mt-7 flex flex-col gap-2.5">
              {edition.proof.map((p) => (
                <li key={p.href}>
                  <ProofLink href={p.href} className="text-[15px] font-semibold text-ink underline decoration-rescue decoration-2 underline-offset-4 hover:text-rescue-ink">
                    {p.label}&nbsp;→
                  </ProofLink>
                </li>
              ))}
            </ul>
          </div>

          <div className="flex flex-col gap-8 lg:col-span-7">
            <div>
              <h3 className="font-readout text-[11px] uppercase tracking-[0.12em] text-muted">What shipped</h3>
              <ul className="mt-3 flex flex-col gap-3">
                {edition.shipped.map((line) => (
                  <li key={line} className="grid grid-cols-[14px_1fr] gap-3 text-[16px] leading-relaxed text-body">
                    <span aria-hidden className="mt-[9px] size-2.5 rotate-45 bg-rescue" />
                    {line}
                  </li>
                ))}
              </ul>
            </div>
            <div className="rounded-xl border-2 border-ink bg-[#d8f5ec] p-5 sm:p-6">
              <h3 className="font-readout text-[11px] uppercase tracking-[0.12em] text-ink">What it means for you</h3>
              <dl className="mt-3">
                {edition.means.map((m) => (
                  <div key={m.who} className="grid grid-cols-1 gap-1 border-t-2 border-ink/10 py-3.5 first:border-t-0 first:pt-1 last:pb-0 sm:grid-cols-[170px_1fr] sm:gap-5">
                    <dt className="text-[14px] font-bold text-ink">{m.who}</dt>
                    <dd className="text-[15px] leading-relaxed text-body">{m.text}</dd>
                  </div>
                ))}
              </dl>
            </div>
          </div>
        </div>

        <div className="grid grid-cols-1 gap-8 border-t-2 border-ink bg-paper-2 p-6 sm:p-8 lg:grid-cols-12">
          <div className="lg:col-span-7">
            <h3 className="font-readout text-[11px] uppercase tracking-[0.12em] text-muted">Shipped before it</h3>
            <ul className="mt-3 flex flex-col gap-2.5">
              {earlier.map((e) => (
                <li key={e.tag} className="grid grid-cols-[96px_1fr] gap-3 text-[15px] leading-snug sm:grid-cols-[110px_72px_1fr]">
                  <time dateTime={e.date} className="font-readout text-[12px] leading-6 text-muted">
                    {e.date}
                  </time>
                  <span className="hidden font-readout text-[12px] leading-6 text-muted sm:inline">{e.tag}</span>
                  <Link href={`/changelog#${e.tag}`} className="font-semibold text-ink underline decoration-ink/30 decoration-2 underline-offset-4 hover:decoration-rescue">
                    {e.headline}
                  </Link>
                </li>
              ))}
            </ul>
            {variant === "band" ? (
              <Link href="/changelog" className="mt-5 inline-block text-[15px] font-semibold text-ink underline decoration-rescue decoration-2 underline-offset-4 hover:text-rescue-ink">
                Every release&nbsp;→
              </Link>
            ) : null}
          </div>
          <div className="lg:col-span-5">
            <h3 className="font-readout text-[11px] uppercase tracking-[0.12em] text-muted">Next on the roadmap</h3>
            <ul className="mt-3 flex flex-col gap-2.5">
              {NEXT_ON_THE_ROADMAP.map((line) => (
                <li key={line} className="grid grid-cols-[14px_1fr] gap-3 text-[15px] leading-snug text-body">
                  <span aria-hidden className="mt-[7px] size-2 rounded-full border-2 border-ink" />
                  {line}
                </li>
              ))}
            </ul>
            <p className="mt-3 text-[13px] text-muted">
              Plans, not promises:{" "}
              <a href="https://github.com/Prashant-thakur77/LifeLine/blob/main/ROADMAP.md" target="_blank" rel="noreferrer noopener" className="underline underline-offset-4">
                the roadmap
              </a>
              .
            </p>
          </div>
        </div>
      </div>
    </section>
  );
}

/** One line on top of every page: the newest release, and a link to read it. */
export function EditionRibbon() {
  const edition = latestEdition();
  return (
    <Link href="/changelog#latest" className="group block border-b-2 border-ink bg-ink text-paper">
      <span className="mx-auto flex h-8 max-w-6xl items-center gap-3 px-4 text-[13px] sm:px-6">
        <span className="shrink-0 rounded-sm bg-rescue px-1.5 py-px font-readout text-[10.5px] uppercase tracking-[0.1em] text-paper">New · {edition.tag}</span>
        <span className="min-w-0 truncate font-semibold">{edition.headline}</span>
        <span className="ml-auto hidden shrink-0 text-sun underline-offset-4 group-hover:underline sm:inline">Read the edition&nbsp;→</span>
      </span>
    </Link>
  );
}
