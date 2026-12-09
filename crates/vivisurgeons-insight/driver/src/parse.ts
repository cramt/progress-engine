// Readers for the insight CLI's plain-text output. Each refuses output it
// does not recognise rather than guessing a number.

import type {
  CoverageRow,
  LintCounts,
  Relexed,
  Roundtrip,
  SnapDiff,
} from "./types.ts";

const COVERAGE_ROW =
  /^(.+?)\s+cards\s+(\d+)\/(\d+)\s+\S+\s+abilities\s+(\d+)\/(\d+)\s+\S+$/;

export function parseCoverage(stdout: string): CoverageRow[] {
  const rows: CoverageRow[] = [];
  for (const line of stdout.split("\n")) {
    const m = COVERAGE_ROW.exec(line);
    if (!m) continue;
    const [, label, co, ct, ao, at] = m;
    rows.push({
      label: (label ?? "").trim(),
      cards: { ok: Number(co), total: Number(ct) },
      abilities: { ok: Number(ao), total: Number(at) },
    });
  }
  if (!rows.some((r) => r.label === "all cards")) {
    throw new Error("insight coverage printed no 'all cards' row");
  }
  return rows;
}

const ROUNDTRIP = /^(\d+)\/(\d+) parsed abilities round-trip/m;

export function parseRoundtrip(stdout: string): Roundtrip {
  const m = ROUNDTRIP.exec(stdout);
  if (!m) throw new Error("insight roundtrip printed no summary line");
  const ok = Number(m[1]);
  const parsed = Number(m[2]);
  return { ok, parsed, failures: parsed - ok };
}

export function parseLint(stdout: string): LintCounts {
  const counts: LintCounts = {};
  for (const line of stdout.split("\n")) {
    const m = /^([a-z][a-z-]*) (\d+)$/.exec(line.trim());
    if (m?.[1] && m[2]) counts[m[1]] = Number(m[2]);
  }
  if (Object.keys(counts).length === 0) {
    throw new Error("insight lint --counts printed no counts");
  }
  return counts;
}

/**
 * `insight failing` prints three lines per failing ability: the rank padded to
 * five columns, then two lines indented six.
 */
export function failingCount(stdout: string): number {
  return stdout.split("\n").filter((l) => /^ {0,4}\d+ \S/.test(l)).length;
}

/**
 * `insight failing`'s output cut into its abilities: a header line, the
 * card's rank and name, then its indented text and where the parse broke.
 */
export function failingBlocks(
  stdout: string,
): { card: string; text: string }[] {
  const blocks: { card: string; text: string }[] = [];
  for (const line of stdout.split("\n")) {
    if (/^ {0,4}\d+ \S/.test(line)) {
      blocks.push({ card: line.trim().replace(/^\d+ /, ""), text: line });
    } else {
      const last = blocks.at(-1);
      if (last && line.trim() !== "") last.text += `\n${line}`;
    }
  }
  return blocks;
}

/**
 * The handoff as a brief carries it: the standing sections (Gotchas, Files
 * that matter, Open findings, ...) and the newest `keep` batch sections, in
 * the file's order. The writers prepend a section a batch and never prune, so
 * by b94 the whole file was 347 KB, 81 batch sections making up 300 KB of
 * it, and every writer carried it through every turn. The rest stays in the
 * file for grep.
 */
export function handoffForBrief(
  text: string,
  keep: number,
): { text: string; dropped: number } {
  const parts = text.split(/(?=^## )/m);
  const history = (h: string) =>
    /^## (b\d+\b|Closed in batch|Open after batch|Batch \d+|Overseer review of b\d+)/.test(
      h,
    );
  let batches = 0;
  let dropped = 0;
  const kept = parts.filter((p) => {
    if (!history(p)) return true;
    if (/^## b\d+\b/.test(p) && batches < keep) {
      batches++;
      return true;
    }
    dropped++;
    return false;
  });
  return { text: kept.join(""), dropped };
}

type Row = { key: string; card: string; text: string; tree: string };

/** A snapshot row is "card | text | tree"; the key is the first two fields. */
export function splitRow(line: string): Row | null {
  const a = line.indexOf(" | ");
  if (a < 0) return null;
  const b = line.indexOf(" | ", a + 3);
  if (b < 0) return null;
  const card = line.slice(0, a);
  const text = line.slice(a + 3, b);
  return { key: `${card} | ${text}`, card, text, tree: line.slice(b + 3) };
}

function byKey(snapshot: string): Map<string, Row[]> {
  const map = new Map<string, Row[]>();
  for (const line of snapshot.split("\n")) {
    const row = splitRow(line);
    if (!row) continue;
    const rows = map.get(row.key);
    if (rows) rows.push(row);
    else map.set(row.key, [row]);
  }
  return map;
}

/** /tmp/insight/sd.sh, ported: lost keys, new keys, and changed trees. */
export function snapDiff(oldText: string, newText: string): SnapDiff {
  const before = byKey(oldText);
  const after = byKey(newText);
  const diff: SnapDiff = { lost: [], added: [], changed: [] };
  for (const key of before.keys()) if (!after.has(key)) diff.lost.push(key);
  for (const [key, rows] of after) {
    const old = before.get(key);
    if (!old) {
      diff.added.push(...rows);
      continue;
    }
    const o = old.map((r) => r.tree).sort();
    const n = rows.map((r) => r.tree).sort();
    if (o.length === n.length && o.every((t, i) => t === n[i])) continue;
    const first = rows[0];
    if (!first) continue;
    diff.changed.push({
      key,
      card: first.card,
      text: first.text,
      old: o,
      new: n,
    });
  }
  diff.lost.sort();
  diff.added.sort((x, y) => x.key.localeCompare(y.key));
  diff.changed.sort((x, y) => x.key.localeCompare(y.key));
  return diff;
}

/** "card | text" rows, by card. */
function textsByCard(rows: string): Map<string, Set<string>> {
  const map = new Map<string, Set<string>>();
  for (const line of rows.split("\n")) {
    const a = line.indexOf(" | ");
    if (a < 0) continue;
    const card = line.slice(0, a);
    const text = line.slice(a + 3);
    const set = map.get(card);
    if (set) set.add(text);
    else map.set(card, new Set([text]));
  }
  return map;
}

/**
 * Unparsed lines whose lexed text is new: not a line before the batch,
 * parsed or not. The corpus is the same on both sides, so only a rewrite
 * before the parse makes one (a parsed line turning unparsed is `lost`).
 * Their old forms are the card's unparsed lines that are no line now.
 */
export function relexed(
  oldSnap: string,
  oldUnparsed: string,
  newSnap: string,
  newUnparsed: string,
): Relexed[] {
  const keys = (snap: string) => new Set(byKey(snap).keys());
  const before = keys(oldSnap);
  const after = keys(newSnap);
  const oldU = textsByCard(oldUnparsed);
  const newU = textsByCard(newUnparsed);
  for (const [card, texts] of oldU)
    for (const t of texts) before.add(`${card} | ${t}`);
  for (const [card, texts] of newU)
    for (const t of texts) after.add(`${card} | ${t}`);
  const out: Relexed[] = [];
  for (const [card, texts] of newU) {
    const now = [...texts].filter((t) => !before.has(`${card} | ${t}`));
    if (now.length === 0) continue;
    const was = [...(oldU.get(card) ?? [])].filter(
      (t) => !after.has(`${card} | ${t}`),
    );
    out.push({ card, was: was.sort(), now: now.sort() });
  }
  return out.sort((x, y) => x.card.localeCompare(y.card));
}
