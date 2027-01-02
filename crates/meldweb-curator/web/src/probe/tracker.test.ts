import { describe, expect, it } from "vitest";
import { createTracker, TRACKING } from "./tracker";

/** What each frame scanned, for frames of these names in turn. */
function run(frames: string[][], confirm = 2, clear = 2): string[][] {
  const tracker = createTracker({ confirm, clear, clearMs: 0 });
  return frames.map((f, i) => tracker.frame(f, i));
}

describe("scanning a stream of frames", () => {
  it("takes a card once it holds for two frames", () => {
    expect(run([["Sol Ring"], ["Sol Ring"]])).toEqual([[], ["Sol Ring"]]);
  });

  it("counts a card lying under the camera once, however long it lies", () => {
    const frames = Array.from({ length: 10 }, () => ["Sol Ring"]);
    expect(run(frames).flat()).toEqual(["Sol Ring"]);
  });

  it("does not take a card read once while it slid into place", () => {
    expect(run([["Llanowar Elves"], ["Sol Ring"], ["Sol Ring"]])).toEqual([
      [],
      [],
      ["Sol Ring"],
    ]);
  });

  it("does not count a card twice for one frame that missed it", () => {
    expect(run([["Sol Ring"], ["Sol Ring"], [], ["Sol Ring"]]).flat()).toEqual([
      "Sol Ring",
    ]);
  });

  it("counts the next copy once the first was taken away", () => {
    expect(
      run([["Sol Ring"], ["Sol Ring"], [], [], ["Sol Ring"], ["Sol Ring"]]),
    ).toEqual([[], ["Sol Ring"], [], [], [], ["Sol Ring"]]);
  });

  it("counts a different card straight after, with no gap", () => {
    expect(
      run([["Sol Ring"], ["Sol Ring"], ["Mana Crypt"], ["Mana Crypt"]]).flat(),
    ).toEqual(["Sol Ring", "Mana Crypt"]);
  });

  it("counts a card that comes back after another card, as a new copy", () => {
    const frames = [
      ["Sol Ring"],
      ["Sol Ring"],
      ["Mana Crypt"],
      ["Mana Crypt"],
      ["Sol Ring"],
      ["Sol Ring"],
    ];
    expect(run(frames).flat()).toEqual(["Sol Ring", "Mana Crypt", "Sol Ring"]);
  });

  it("takes each of several cards in one frame, in its order", () => {
    expect(
      run([
        ["Sol Ring", "Mana Crypt"],
        ["Mana Crypt", "Sol Ring"],
      ]),
    ).toEqual([[], ["Mana Crypt", "Sol Ring"]]);
  });

  it("counts two copies in one frame as one", () => {
    expect(
      run([
        ["Island", "Island"],
        ["Island", "Island"],
      ]).flat(),
    ).toEqual(["Island"]);
  });

  it("takes on the first frame when told to", () => {
    expect(run([["Sol Ring"]], 1)).toEqual([["Sol Ring"]]);
  });

  it("says which cards it is holding", () => {
    const tracker = createTracker({ confirm: 2, clear: 2, clearMs: 0 });
    tracker.frame(["Sol Ring"]);
    expect(tracker.holding("Sol Ring")).toBe(false);
    tracker.frame(["Sol Ring"]);
    expect(tracker.holding("Sol Ring")).toBe(true);
    tracker.frame([]);
    expect(tracker.holding("Sol Ring")).toBe(true);
    tracker.frame([]);
    expect(tracker.holding("Sol Ring")).toBe(false);
  });

  it("holds a card through quick missed frames until it is gone long enough", () => {
    const tracker = createTracker({ confirm: 1, clear: 2, clearMs: 600 });
    expect(tracker.frame(["Sol Ring"], 0)).toEqual(["Sol Ring"]);
    tracker.frame([], 100);
    tracker.frame([], 200);
    tracker.frame([], 300);
    expect(tracker.frame(["Sol Ring"], 400)).toEqual([]);
    tracker.frame([], 500);
    tracker.frame([], 1100);
    expect(tracker.frame(["Sol Ring"], 1200)).toEqual(["Sol Ring"]);
  });

  it("keeps what it holds when the speed changes", () => {
    const tracker = createTracker(TRACKING.careful);
    tracker.frame(["Sol Ring"]);
    expect(tracker.frame(["Sol Ring"])).toEqual(["Sol Ring"]);
    tracker.setOptions(TRACKING.fast);
    expect(tracker.frame(["Sol Ring"])).toEqual([]);
    expect(tracker.frame(["Mana Crypt"])).toEqual(["Mana Crypt"]);
  });
});
