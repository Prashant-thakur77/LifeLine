import { existsSync, readFileSync } from "node:fs";
import { expect, test } from "vitest";
import { parseChangelog } from "../src/lib/changelog";
import { EDITIONS, editionDate, editionNumber, latestEdition, publishedEditions, type Edition } from "../src/lib/editions";

const root = (name: string) => new URL(`../../../${name}`, import.meta.url);
const releases = parseChangelog(readFileSync(root("CHANGELOG.md"), "utf8")).flatMap((c) => c.releases);

test("every published edition is a release in CHANGELOG.md, with its date", () => {
  for (const e of publishedEditions()) {
    const release = releases.find((r) => r.tag === e.tag);
    expect(release, e.tag).toBeDefined();
    expect(release!.date).toBe(e.date);
  }
});

test("the latest edition is the newest release in CHANGELOG.md", () => {
  expect(latestEdition().tag).toBe(releases[0]!.tag);
});

test("an unpublished edition is never shown, and v3 is published as v1.16.0 after Soham's approval", () => {
  expect(EDITIONS.find((e) => e.tag === "v3-intents")).toBeUndefined();
  expect(latestEdition().tag).toBe("v1.16.0");
  expect(latestEdition().caveat).toMatch(/testnet/);
  expect(latestEdition().caveat).toMatch(/plain account/);
  const only = (published: boolean): Edition[] => [{ ...EDITIONS[1]!, tag: "v9.9.9", date: "2099-01-01", published }, EDITIONS[1]!];
  expect(latestEdition(only(false)).tag).toBe(EDITIONS[1]!.tag);
  expect(latestEdition(only(true)).tag).toBe("v9.9.9");
  expect(() => latestEdition([])).toThrow(/no published edition/);
});

test("each published edition says what shipped, what it means for whom, where it runs, and how to check", () => {
  for (const e of publishedEditions()) {
    expect(e.shipped.length, e.tag).toBeGreaterThan(0);
    expect(e.means.length, e.tag).toBeGreaterThan(0);
    expect(new Set(e.means.map((m) => m.who)).size, e.tag).toBe(e.means.length);
    expect(e.caveat.length, e.tag).toBeGreaterThan(0);
    expect(e.proof.length, e.tag).toBeGreaterThan(0);
  }
});

test("its links go to pages the site has and files the repo has", () => {
  for (const e of publishedEditions()) {
    for (const { href } of e.proof) {
      if (href.startsWith("/")) {
        const route = href.split("#")[0]!.slice(1);
        expect(existsSync(new URL(`../src/app/${route}/page.tsx`, import.meta.url)), href).toBe(true);
      } else {
        const file = /github\.com\/Prashant-thakur77\/LifeLine\/blob\/main\/(.+)$/.exec(href)?.[1];
        if (file) expect(existsSync(root(file)), href).toBe(true);
        else expect(href).toMatch(/^https:\/\/github\.com\/Prashant-thakur77\/LifeLine\/releases\/tag\/v1\.\d+\.\d+$/);
      }
    }
  }
});

test("dates and numbers read as printed", () => {
  expect(editionDate("2026-12-02")).toBe("2 December 2026");
  expect(editionNumber("v1.15.0")).toBe("15");
  expect(editionNumber("hackathon-submission")).toBeNull();
});
