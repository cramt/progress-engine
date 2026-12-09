import { basename } from "node:path";
import { log, must, run, tail } from "./sh.ts";

const TRUNK = "main";
let BRANCH = TRUNK;

/**
 * The branch the driver commits to and pushes. Any branch but main also takes
 * in origin/main before every batch (see preflight), so the human merges it
 * back into main and no batch builds on a stale main.
 */
export function setBranch(b: string): void {
  BRANCH = b;
}

export const branchName = (): string => BRANCH;

export async function head(repo: string): Promise<string> {
  return must("git", ["rev-parse", "HEAD"], { cwd: repo });
}

export async function branch(repo: string): Promise<string> {
  return must("git", ["rev-parse", "--abbrev-ref", "HEAD"], { cwd: repo });
}

/** origin/<branch> as this clone last saw it, without fetching. */
export async function originMain(repo: string): Promise<string> {
  return must("git", ["rev-parse", `origin/${BRANCH}`], { cwd: repo });
}

export async function dirty(repo: string): Promise<string> {
  return must("git", ["status", "--porcelain"], { cwd: repo });
}

export async function isAncestor(
  repo: string,
  ancestor: string,
  descendant: string,
): Promise<boolean> {
  const r = await run(
    "git",
    ["merge-base", "--is-ancestor", ancestor, descendant],
    { cwd: repo },
  );
  return r.code === 0;
}

export type Commit = { sha: string; subject: string; body: string };

/**
 * The semantics rows a range added or changed: each row is one file under
 * `semantics/`, named for its id.
 */
export async function semanticsRowsChanged(
  repo: string,
  from: string,
  to: string,
  semanticsDir: string,
): Promise<string[]> {
  const out = await must(
    "git",
    [
      "diff",
      "--name-only",
      "--diff-filter=AM",
      `${from}..${to}`,
      "--",
      semanticsDir,
    ],
    { cwd: repo },
  );
  return out
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l.endsWith(".md") && !l.endsWith("/README.md"))
    .map((l) => basename(l, ".md"))
    .sort();
}

export async function commitsSince(
  repo: string,
  base: string,
): Promise<Commit[]> {
  const out = await must(
    "git",
    ["log", "--reverse", "--format=%H%x1f%s%x1f%b%x1e", `${base}..HEAD`],
    { cwd: repo },
  );
  return out
    .split("\x1e")
    .map((c) => c.trim())
    .filter(Boolean)
    .map((c) => {
      const [sha = "", subject = "", body = ""] = c.split("\x1f");
      return { sha, subject, body };
    });
}

/**
 * The first of the batch's commits (those past `baseline` on HEAD) that
 * origin/main already holds, or null. Only that means the batch was pushed;
 * origin/main moving on its own is someone else's push, which the push's
 * rebase handles.
 */
export async function batchCommitOnOrigin(
  repo: string,
  baseline: string,
): Promise<string | null> {
  const onOrigin = new Set(
    (
      await must("git", ["rev-list", `${baseline}..origin/${BRANCH}`], {
        cwd: repo,
      })
    )
      .split("\n")
      .filter(Boolean),
  );
  const mine = await commitsSince(repo, baseline);
  return mine.find((c) => onOrigin.has(c.sha))?.sha ?? null;
}

/**
 * The origin commit HEAD now sits on, when that is past `baseline`: the
 * batch's commits were rebased onto a newer origin (a push that rebased and
 * then died before pushing, or the writer pulling). Its commits are then the
 * ones past that commit, and origin's own past the baseline are not the
 * batch's. Null when HEAD still grows from the baseline.
 */
export async function rebasedOnto(
  repo: string,
  baseline: string,
): Promise<string | null> {
  await must("git", ["fetch", "-q", "origin", BRANCH], { cwd: repo });
  const mb = await must("git", ["merge-base", "HEAD", `origin/${BRANCH}`], {
    cwd: repo,
  });
  return mb !== baseline && (await isAncestor(repo, baseline, mb)) ? mb : null;
}

export type Preflight =
  | { kind: "ready"; head: string }
  | { kind: "refused"; reason: string };

/**
 * A batch may only start on a clean main that matches origin/main, so every
 * commit past the baseline is the writer's and resetting can lose nothing else.
 * A clone merely behind origin (someone else pushed since the last batch) is
 * fast-forwarded; one holding a commit origin lacks is refused.
 */
export async function preflight(repo: string): Promise<Preflight> {
  const b = await branch(repo);
  if (b !== BRANCH)
    return { kind: "refused", reason: `on ${b}, not ${BRANCH}` };
  const d = await dirty(repo);
  if (d) return { kind: "refused", reason: `working tree is dirty:\n${d}` };
  await must("git", ["fetch", "origin", BRANCH], { cwd: repo });
  let h = await head(repo);
  const o = await originMain(repo);
  if (h !== o && (await isAncestor(repo, h, o))) {
    await must("git", ["merge", "--ff-only", "-q", `origin/${BRANCH}`], {
      cwd: repo,
    });
    log("git", `fast-forwarded ${BRANCH} ${h.slice(0, 7)} to ${o.slice(0, 7)}`);
    h = o;
  }
  if (h !== o) {
    return {
      kind: "refused",
      reason: `${BRANCH} ${h.slice(0, 7)} is not origin/${BRANCH} ${o.slice(0, 7)}`,
    };
  }
  return BRANCH === TRUNK ? { kind: "ready", head: h } : takeInTrunk(repo, h);
}

/**
 * Merges origin/main into the branch (a fast-forward when main holds nothing
 * but the branch's own merged commits) and pushes it at once, so the baseline
 * is on origin. A conflict or a rejected push leaves the
 * branch where it was.
 */
async function takeInTrunk(repo: string, h: string): Promise<Preflight> {
  await must("git", ["fetch", "origin", TRUNK], { cwd: repo });
  if (await isAncestor(repo, `origin/${TRUNK}`, h))
    return { kind: "ready", head: h };
  const m = await run(
    "git",
    [
      "merge",
      "--no-edit",
      "-m",
      `insight: take in ${TRUNK}`,
      `origin/${TRUNK}`,
    ],
    { cwd: repo },
  );
  if (m.code !== 0) {
    await run("git", ["merge", "--abort"], { cwd: repo });
    return {
      kind: "refused",
      reason: `merging origin/${TRUNK} into ${BRANCH} conflicted:\n${tail(`${m.stdout}\n${m.stderr}`, 12)}`,
    };
  }
  const p = await pushOnce(repo);
  if (p.kind === "rejected") {
    await must("git", ["reset", "--hard", h], { cwd: repo });
    return {
      kind: "refused",
      reason: `pushing ${BRANCH} with origin/${TRUNK} merged in: ${p.detail}`,
    };
  }
  log("git", `took in origin/${TRUNK}; ${BRANCH} at ${p.head.slice(0, 7)}`);
  return { kind: "ready", head: p.head };
}

async function pushOnce(
  repo: string,
): Promise<
  { kind: "pushed"; head: string } | { kind: "rejected"; detail: string }
> {
  const r = await run("git", ["push", "origin", BRANCH], { cwd: repo });
  if (r.code !== 0)
    return { kind: "rejected", detail: tail(r.stderr || r.stdout, 8) };
  const h = await head(repo);
  const o = await originMain(repo);
  if (h !== o)
    return {
      kind: "rejected",
      detail: `pushed, but origin/${BRANCH} is ${o}, not ${h}`,
    };
  return { kind: "pushed", head: h };
}

/** Fetches and rebases main onto origin/main; a conflicted rebase is aborted. */
async function rebaseOntoOrigin(
  repo: string,
): Promise<
  | { kind: "rebased"; onto: string }
  | { kind: "conflict"; onto: string; detail: string }
> {
  await must("git", ["fetch", "origin", BRANCH], { cwd: repo });
  const onto = await originMain(repo);
  const r = await run("git", ["rebase", `origin/${BRANCH}`], { cwd: repo });
  if (r.code === 0) return { kind: "rebased", onto };
  await run("git", ["rebase", "--abort"], { cwd: repo });
  return {
    kind: "conflict",
    onto,
    detail: tail(`${r.stdout}\n${r.stderr}`, 12),
  };
}

/**
 * What a rebase brought in, by the files origin's new commits touch:
 * - `skills`: only `.claude/`, which nothing built or measured reads.
 * - `elsewhere`: nothing Insight's build, tests or measurements read (another
 *   product's crate), so only the workspace-wide gates can move.
 * - `insight`: anything Insight reads, so every gate and ratchet can move.
 */
export type Incoming = "skills" | "elsewhere" | "insight";

// What `cargo test -p vivisurgeons-insight` and the `insight` binary read: the
// crate (its vocab, golden and snapshot files included), the workspace's
// manifest, lockfile and toolchain, and the patched crates.io copies.
const INSIGHT_INPUTS = [
  "crates/vivisurgeons-insight/",
  "Cargo.toml",
  "Cargo.lock",
  "rust-toolchain.toml",
  "vendor/",
  ".cargo/",
];

export function incoming(files: string[]): Incoming {
  // An empty diff (origin moved by a merge that changed nothing) proves
  // nothing about the tree, so it gets the full re-gate.
  if (files.length === 0) return "insight";
  if (files.every((f) => f.startsWith(".claude/"))) return "skills";
  const reads = (f: string) =>
    INSIGHT_INPUTS.some((i) => (i.endsWith("/") ? f.startsWith(i) : f === i));
  return files.some(reads) ? "insight" : "elsewhere";
}

async function incomingSince(
  repo: string,
  before: string,
  onto: string,
): Promise<Incoming> {
  const files = (
    await must("git", ["diff", "--name-only", `${before}...${onto}`], {
      cwd: repo,
    })
  )
    .split("\n")
    .filter((f) => f !== "");
  return incoming(files);
}

export type Unpushed<F> =
  | { kind: "conflict"; onto: string; detail: string }
  | { kind: "gates"; onto: string; failure: F }
  | { kind: "rejected"; attempts: number; detail: string }
  | { kind: "error"; detail: string };

export type PushResult<P, F> =
  /** `regated` is the last re-gate's value, or null when main never moved. */
  | { kind: "pushed"; head: string; rebases: number; regated: P | null }
  | { kind: "unpushed"; branch: string; resetTo: string; cause: Unpushed<F> }
  | { kind: "refused"; reason: string; cause: Unpushed<F> };

/**
 * Pushes main. When someone else pushed first, rebases onto origin/main and
 * asks `regate` whether the rebased commits still pass against what is there
 * now, then tries again, at most `rebases` times. Anything that stops the push
 * (a conflict, a failed re-gate, a lost race every time, a git error) parks
 * main's commits on `parkAs` and resets main to origin/main; it never throws.
 */
export async function pushRebasing<P, F>(
  repo: string,
  o: {
    rebases: number;
    parkAs: string;
    regate: (
      onto: string,
      attempt: number,
      came: Exclude<Incoming, "skills">,
    ) => Promise<{ ok: true; value: P } | { ok: false; failure: F }>;
  },
): Promise<PushResult<P, F>> {
  let regated: P | null = null;
  let cause: Unpushed<F>;
  try {
    for (let attempt = 0; ; attempt++) {
      const p = await pushOnce(repo);
      if (p.kind === "pushed")
        return { kind: "pushed", head: p.head, rebases: attempt, regated };
      if (attempt >= o.rebases) {
        cause = { kind: "rejected", attempts: attempt + 1, detail: p.detail };
        break;
      }
      log(
        "push",
        `rejected (${p.detail.split("\n")[0]}); rebasing onto origin/${BRANCH}`,
      );
      const before = await must("git", ["rev-parse", "HEAD"], { cwd: repo });
      const rb = await rebaseOntoOrigin(repo);
      if (rb.kind === "conflict") {
        cause = { kind: "conflict", onto: rb.onto, detail: rb.detail };
        break;
      }
      // Skills are read by the writer, never by the build or a ratchet, so a
      // skill-only push from the overseer or the other product's batch leaves
      // the gates standing, instead of costing a re-gate and a rebase slot.
      const came = await incomingSince(repo, before, rb.onto);
      if (came === "skills") {
        log(
          "push",
          `rebased onto ${rb.onto.slice(0, 7)}; only .claude/ came in, so the gates stand`,
        );
        continue;
      }
      log(
        "push",
        came === "elsewhere"
          ? `rebased onto ${rb.onto.slice(0, 7)}; nothing Insight reads came in, so only the workspace gates run again`
          : `rebased onto ${rb.onto.slice(0, 7)}; gating again`,
      );
      const g = await o.regate(rb.onto, attempt + 1, came);
      if (!g.ok) {
        cause = { kind: "gates", onto: rb.onto, failure: g.failure };
        break;
      }
      regated = g.value;
    }
  } catch (e) {
    cause = {
      kind: "error",
      detail: e instanceof Error ? e.message : String(e),
    };
  }
  try {
    const parked = await parkOnOrigin(repo, o.parkAs);
    return parked.kind === "parked"
      ? {
          kind: "unpushed",
          branch: parked.branch,
          resetTo: parked.resetTo,
          cause,
        }
      : { kind: "refused", reason: parked.reason, cause };
  } catch (e) {
    return {
      kind: "refused",
      reason: e instanceof Error ? e.message : String(e),
      cause,
    };
  }
}

/**
 * Parks main's commits on a branch and resets main to origin/main. It drops
 * nothing that isn't on the new branch, so it needs only a clean main: an
 * origin that moved since the baseline (Chancellor pushes while Insight
 * writes) is no reason to stop for a human, as it was for batch 45.
 */
export async function parkOnOrigin(
  repo: string,
  name: string,
): Promise<
  | { kind: "parked"; branch: string; resetTo: string }
  | { kind: "refused"; reason: string }
> {
  // A re-gate that died mid-rebase can leave one open.
  await run("git", ["rebase", "--abort"], { cwd: repo });
  const b = await branch(repo);
  if (b !== BRANCH)
    return { kind: "refused", reason: `on ${b}, not ${BRANCH}` };
  const d = await dirty(repo);
  if (d) return { kind: "refused", reason: `working tree is dirty:\n${d}` };
  const target = await freeBranchName(repo, name);
  await must("git", ["branch", target, "HEAD"], { cwd: repo });
  // A rejected push doesn't move origin/main; without the network this resets
  // to the stale one, and the next preflight says so.
  await run("git", ["fetch", "origin", BRANCH], { cwd: repo });
  const o = await originMain(repo);
  await must("git", ["reset", "--hard", o], { cwd: repo });
  log(
    "git",
    `commits parked on ${target}; ${BRANCH} reset to origin/${BRANCH} ${o.slice(0, 7)}`,
  );
  return { kind: "parked", branch: target, resetTo: o };
}

async function freeBranchName(repo: string, name: string): Promise<string> {
  const exists = await run("git", ["rev-parse", "--verify", "--quiet", name], {
    cwd: repo,
  });
  return exists.code === 0 ? `${name}-${Date.now()}` : name;
}

/**
 * Replays a parked batch's commits onto HEAD, skipping any whose change
 * origin already holds (an overseer may have landed them by hand). A
 * conflict puts HEAD back where it was and leaves the branch for a human.
 */
export async function adopt(
  repo: string,
  parked: string,
): Promise<
  { kind: "adopted"; commits: string[] } | { kind: "conflict"; detail: string }
> {
  const start = await head(repo);
  const r = await must(
    "git",
    [
      "rev-list",
      "--reverse",
      "--no-merges",
      "--right-only",
      "--cherry-pick",
      `HEAD...${parked}`,
    ],
    { cwd: repo },
  );
  const commits = r.split("\n").filter(Boolean);
  if (commits.length === 0) return { kind: "adopted", commits };
  const pick = await run("git", ["cherry-pick", ...commits], { cwd: repo });
  if (pick.code !== 0) {
    await run("git", ["cherry-pick", "--abort"], { cwd: repo });
    await must("git", ["reset", "--hard", start], { cwd: repo });
    return { kind: "conflict", detail: (pick.stderr || pick.stdout).trim() };
  }
  log("git", `adopted ${commits.length} commits from ${parked}`);
  return { kind: "adopted", commits };
}
