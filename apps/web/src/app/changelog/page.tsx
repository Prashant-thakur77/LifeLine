import { readFileSync } from "node:fs";
import { join } from "node:path";
import type { Metadata } from "next";
import { LatestEdition } from "../../components/LatestEdition";
import { PageHeader } from "../../components/ui";
import { parseChangelog } from "../../lib/changelog";
import { publishedEditions } from "../../lib/editions";

export const metadata: Metadata = { title: "What's new", description: "The latest edition of Lifeline, what it means for traders, builders and anyone checking, and every release before it." };

const REPO = "https://github.com/Prashant-thakur77/LifeLine";
// Read when the site is built: the page and the repo's file can't say different things.
const chapters = parseChangelog(readFileSync(join(process.cwd(), "..", "..", "CHANGELOG.md"), "utf8"));
const meaning = new Map(publishedEditions().map((e) => [e.tag, e]));

export default function ChangelogPage() {
  return (
    <>
      <PageHeader eyebrow="What's new" title="Shipping, in the open">
        The latest edition first: what shipped, what it means for you, and how to check it. Then every release, what was submitted for NEAR HACKATHON and what came after it. Dates are UTC.
      </PageHeader>
      <LatestEdition variant="page" />
      {chapters.map((chapter) => (
        <section key={chapter.title} className="mb-10 overflow-hidden rounded-xl border-2 border-ink bg-card">
          <h2 className={`border-b-2 border-ink px-5 py-4 text-[clamp(24px,3vw,38px)] font-extrabold uppercase leading-none [font-variation-settings:'wdth'_72] ${chapter.title.startsWith("Submitted") ? "bg-sun" : "bg-sea text-paper"}`}>{chapter.title}</h2>
          <ol>
            {chapter.releases.map((r) => {
              const submitted = r.tag === "hackathon-submission";
              const edition = meaning.get(r.tag);
              return (
                <li key={r.tag} id={r.tag} className={`scroll-mt-28 grid gap-x-5 gap-y-1 border-t-2 border-ink/10 px-5 py-4 first:border-t-0 sm:grid-cols-[110px_200px_1fr] ${submitted ? "bg-[#fff1c9]" : ""}`}>
                  <time dateTime={r.date} className="font-readout text-[12.5px] leading-6 text-muted">{r.date}</time>
                  <a href={submitted ? `${REPO}/tree/${r.tag}` : `${REPO}/releases/tag/${r.tag}`} target="_blank" rel="noreferrer noopener" className="break-words text-[16px] font-bold text-ink underline decoration-2 underline-offset-4">
                    {r.tag}
                  </a>
                  <div>
                    <p className="text-[15px] leading-relaxed text-body">{r.line}</p>
                    {edition ? (
                      <dl className="mt-3 flex flex-col gap-1.5 border-l-4 border-safe pl-3">
                        {edition.means.map((m) => (
                          <div key={m.who} className="text-[14px] leading-relaxed">
                            <dt className="inline font-bold text-ink">{m.who}: </dt>
                            <dd className="inline text-body">{m.text}</dd>
                          </div>
                        ))}
                      </dl>
                    ) : null}
                  </div>
                </li>
              );
            })}
          </ol>
        </section>
      ))}
    </>
  );
}
