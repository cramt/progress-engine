import assert from "node:assert/strict";
import { test } from "node:test";
import { ciSection, ciState } from "./ci.ts";

const r = (headSha: string, status: string, conclusion: string) => ({
  headSha,
  status,
  conclusion,
  url: `https://ci/${headSha}`,
});

test("the newest finished run decides, past one still running", () => {
  assert.deepEqual(
    ciState([r("b", "in_progress", ""), r("a", "completed", "failure")]),
    { kind: "red", sha: "a", url: "https://ci/a" },
  );
  assert.deepEqual(
    ciState([r("c", "completed", "success"), r("a", "completed", "failure")]),
    { kind: "green", sha: "c" },
  );
});

test("a cancelled run or no run is no verdict, and only red reaches the brief", () => {
  const cancelled = ciState([r("a", "completed", "cancelled")]);
  assert.equal(cancelled.kind, "unknown");
  assert.equal(ciState([]).kind, "unknown");
  assert.equal(ciSection(cancelled), "");
  assert.equal(ciSection({ kind: "green", sha: "a" }), "");
  assert.match(
    ciSection({ kind: "red", sha: "abcdef12", url: "https://ci/x" }),
    /CI on main is red[\s\S]*abcdef1[\s\S]*https:\/\/ci\/x/,
  );
});
