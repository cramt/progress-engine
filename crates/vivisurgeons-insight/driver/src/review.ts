import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type {
  Finding,
  Relexed,
  ReviewInput,
  SnapDiff,
  Sweep,
} from "./types.ts";

function chunks<T>(xs: T[], size: number): T[][] {
  const out: T[][] = [];
  for (let i = 0; i < xs.length; i += size) out.push(xs.slice(i, i + size));
  return out;
}

/** Evenly spaced, so the same diff always yields the same sample. */
export function sample<T>(xs: T[], cap: number): T[] {
  if (xs.length <= cap) return xs;
  const step = xs.length / cap;
  return Array.from({ length: cap }, (_, i) => xs[Math.floor(i * step)] as T);
}

/**
 * What a changed tree's edit did, as the sets of tokens it added and removed.
 * A refactor that adds one field to 800 trees gives them all one signature,
 * and the 16 trees whose meaning moved in the same batch another.
 */
export function editSignature(old: string[], now: string[]): string {
  const bag = (ts: string[]) => {
    const m = new Map<string, number>();
    for (const t of ts.join(" ").match(/[A-Za-z_][A-Za-z0-9_]*|\d+|\S/g) ?? [])
      m.set(t, (m.get(t) ?? 0) + 1);
    return m;
  };
  const a = bag(old);
  const b = bag(now);
  const more = (x: Map<string, number>, y: Map<string, number>) =>
    [...x]
      .filter(([t, n]) => n > (y.get(t) ?? 0))
      .map(([t]) => t)
      .sort();
  return `+${more(b, a).join(" ")} -${more(a, b).join(" ")}`;
}

/**
 * Up to `cap` changed trees, split fairly across edit signatures, smallest
 * first: a signature smaller than its fair share is read whole, and what it
 * leaves over goes to the bigger ones, each sampled evenly. An even sample
 * over the whole diff starves the rare edits: b97 changed 898 trees, 882 of
 * them representation only, and 3 of the 16 that moved a meaning reached a
 * blind reviewer; Arm the Cathars' vigilance-for-one-target fault was among
 * the 13 nobody read.
 */
export function sampleChanged<T extends { old: string[]; new: string[] }>(
  changed: T[],
  cap: number,
): T[] {
  if (changed.length <= cap) return changed;
  const groups = new Map<string, number[]>();
  changed.forEach((r, i) => {
    const sig = editSignature(r.old, r.new);
    groups.set(sig, [...(groups.get(sig) ?? []), i]);
  });
  const bySize = [...groups.values()].sort((x, y) => x.length - y.length);
  const picked = new Set<number>();
  let left = cap;
  bySize.forEach((g, n) => {
    const take = sample(g, Math.floor(left / (bySize.length - n)));
    for (const i of take) picked.add(i);
    left -= take.length;
  });
  return changed.filter((_, i) => picked.has(i));
}

const HEADS = {
  new: "# New trees: abilities that did not parse before this batch.\n",
  changed:
    "# Changed trees: abilities whose tree this batch changed. `-` is before, `+` after.\n",
  relexed:
    "# Relexed lines: lines that still do not parse, whose text as the grammar reads it (the card's name as `~`) this batch changed. `-` is before, `+` after, `oracle` the card.\n",
} as const;

/**
 * The sibling reviewer's input: the batch's commits and the snapshot after
 * them. Blind reviewers see only moved trees, so a fix narrower than its shape
 * ("a" but not "one of them") leaves wrong trees nobody reads; this reviewer
 * sweeps each commit's shape over every tree.
 */
export function siblingsInput(
  dir: string,
  range: { from: string; to: string },
  commits: { sha: string; subject: string }[],
  snapshot: string,
  rows: string[],
): ReviewInput {
  mkdirSync(dir, { recursive: true });
  const path = join(dir, "siblings.txt");
  writeFileSync(
    path,
    `# Siblings: each commit's shape, swept over the whole snapshot.\n\nrange: ${range.from}..${range.to}\nsnapshot: ${snapshot}\n\n${commits
      .map((c) => `- ${c.sha.slice(0, 8)} ${c.subject}`)
      .join("\n")}\n\nrows to sweep (each needs a sweep in the findings): ${
      rows.length ? rows.map((r) => `[${r}]`).join(" ") : "none"
    }\n`,
  );
  return {
    label: "siblings",
    kind: "siblings",
    path,
    trees: commits.length,
    rows,
  };
}

/**
 * The reviewers' inputs: every new tree, a sample of the changed ones that
 * reads every edit signature (`sampleChanged`),
 * and every relexed card, in files of about `size` entries. `oracle` holds
 * the relexed cards' Oracle text.
 */
export function buildInputs(
  diff: SnapDiff,
  relexed: Relexed[],
  oracle: Map<string, string>,
  dir: string,
  size: number,
  changedCap: number,
): ReviewInput[] {
  mkdirSync(dir, { recursive: true });
  const inputs: ReviewInput[] = [];
  const write = (kind: keyof typeof HEADS, i: number, body: string[]) => {
    const label = `${kind}-${i + 1}`;
    const path = join(dir, `${label}.txt`);
    writeFileSync(path, `${HEADS[kind]}\n${body.join("\n\n")}\n`);
    inputs.push({ label, kind, path, trees: body.length });
  };
  chunks(diff.added, size).forEach((c, i) => {
    write(
      "new",
      i,
      c.map((r) => `== ${r.card}\n  text: ${r.text}\n  tree: ${r.tree}`),
    );
  });
  const picked = sampleChanged(diff.changed, changedCap);
  chunks(picked, size).forEach((c, i) => {
    write(
      "changed",
      i,
      c.map(
        (r) =>
          `== ${r.card}\n  text: ${r.text}\n${r.old.map((t) => `  - ${t}`).join("\n")}\n${r.new
            .map((t) => `  + ${t}`)
            .join("\n")}`,
      ),
    );
  });
  chunks(relexed, size).forEach((c, i) => {
    write(
      "relexed",
      i,
      c.map(
        (r) =>
          `== ${r.card}\n  oracle: ${(oracle.get(r.card) ?? "(not in the bulk file)").replaceAll("\n", " / ")}\n${r.was
            .map((t) => `  - ${t}`)
            .join("\n")}\n${r.now.map((t) => `  + ${t}`).join("\n")}`,
      ),
    );
  });
  return inputs;
}

/** The findings file, in the shape the manual reviews used. */
export function findingsMarkdown(
  batch: number,
  input: ReviewInput,
  findings: Finding[],
  sweeps: Sweep[] = [],
): string {
  const game = findings.filter((f) => f.severity === "game");
  const minor = findings.filter((f) => f.severity === "minor");
  const regressions = findings.filter((f) => f.regression).length;
  const line = (f: Finding) =>
    `**${f.card}**: ${f.regression ? "REGRESSION. " : ""}${f.node} should be ${f.should_be}.${
      f.semantics_row ? ` (SEMANTICS: ${f.semantics_row})` : ""
    }`;
  return [
    `# Blind review: b${batch} ${input.label} (${input.trees} trees, ${game.length} game-changing, ${minor.length} minor, ${regressions} regression)`,
    "",
    "## Changes the game",
    ...(game.length ? game.map((f, i) => `${i + 1}. ${line(f)}`) : ["None."]),
    "",
    "## Minor",
    ...(minor.length ? minor.map((f) => `- ${line(f)}`) : ["None."]),
    "",
    ...(sweeps.length
      ? [
          "## Sweeps",
          ...sweeps.map(
            (s) =>
              `- [${s.row}]: ${s.greps.map((g) => `"${g.phrase}" ${g.hits}`).join(", ")}`,
          ),
          "",
        ]
      : []),
  ].join("\n");
}
