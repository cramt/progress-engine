// What CI last said about origin/main. Batches gate on cargo, CI on
// `nix flake check`, and the two can disagree: 187feeb0 added a test reading
// SEMANTICS.md, which crane's source filter dropped, and main stayed red for
// three and a half days of green batches until someone happened to look. So
// every batch starts by asking, and a red main goes first in its brief.

import { run } from "./sh.ts";

export type CiRun = {
  headSha: string;
  status: string;
  conclusion: string;
  url: string;
};

export type CiState =
  | { kind: "green"; sha: string }
  | { kind: "red"; sha: string; url: string }
  | { kind: "unknown"; reason: string };

/** The newest finished push run on main decides; one still running says nothing yet. */
export function ciState(runs: unknown): CiState {
  if (!Array.isArray(runs)) return { kind: "unknown", reason: "not a list" };
  const done = (runs as CiRun[]).find((r) => r?.status === "completed");
  if (!done) return { kind: "unknown", reason: "no finished CI run on main" };
  if (done.conclusion === "success")
    return { kind: "green", sha: done.headSha };
  // cancelled or skipped is not a verdict on the code
  if (done.conclusion !== "failure")
    return { kind: "unknown", reason: `last run ${done.conclusion}` };
  return { kind: "red", sha: done.headSha, url: done.url };
}

export async function ciOnMain(repo: string): Promise<CiState> {
  const r = await run(
    "gh",
    [
      "run",
      "list",
      "--workflow",
      "CI",
      "--branch",
      "main",
      "--event",
      "push",
      "--limit",
      "10",
      "--json",
      "headSha,status,conclusion,url",
    ],
    { cwd: repo },
  );
  if (r.code !== 0)
    return {
      kind: "unknown",
      reason: `gh exited ${r.code}: ${r.stderr.trim()}`,
    };
  try {
    return ciState(JSON.parse(r.stdout));
  } catch (e) {
    return { kind: "unknown", reason: `gh printed no JSON: ${e}` };
  }
}

/** The brief's section: empty unless main is red. */
export function ciSection(s: CiState): string {
  if (s.kind !== "red") return "";
  return `## CI on main is red: fix it first

The last finished CI run on main, at ${s.sha.slice(0, 7)}, failed:
${s.url}. Your cargo gates do not run \`nix flake check\`, so they can be
green while CI is not. Read \`gh run view --log-failed\` on that run, find
the commit that broke it (\`gh run list --workflow CI --branch main\`), and
make your first commit the fix, under an \`insight: \` subject that says what
was broken. If the failure is in another product and not insight's doing,
say so at the top of the handoff and carry on with the work below.

`;
}
