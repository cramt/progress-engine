/**
 * When a stream of frames has scanned a card, and when the same card may
 * count again. Continuous scanning reads the table a frame at a time, so a
 * card lying under the camera is in every frame until it is taken away; it is
 * one copy, not one per frame.
 *
 * A card is taken once it has been in `confirm` frames in a row, so a card
 * still sliding into place, read wrongly once, is not added. It is taken
 * once, and counts again only after it has been out of `clear` frames in a
 * row, and for `clearMs`: taken away, or covered by the hand putting the
 * next copy down. One missed detection with the card still there is not
 * enough to count it twice, and nor are a few at the hash reader's ten frames
 * a second.
 *
 * Cards are told apart by name. The engine's printing is a guess that can
 * change between two frames of the same card (docs/research/probe-in-curator.md),
 * and the name is what it gets right.
 */
export interface TrackerOptions {
  confirm: number;
  clear: number;
  clearMs: number;
}

/** The two speeds a scan runs at: careful is the default. */
export const TRACKING = {
  careful: { confirm: 2, clear: 2, clearMs: 600 },
  /** Counts on the first frame that reads a card, misreads and all. */
  fast: { confirm: 1, clear: 2, clearMs: 600 },
} satisfies Record<string, TrackerOptions>;

export type Speed = keyof typeof TRACKING;

interface Seen {
  /** Frames in a row it has been in, and out of. */
  streak: number;
  missed: number;
  /** When it was last in a frame, in ms. */
  lastSeen: number;
  taken: boolean;
}

export interface Tracker {
  /**
   * One frame's card names, taken at `now` ms; returns the ones it scanned,
   * each once, in the frame's order.
   */
  frame(names: readonly string[], now?: number): string[];
  /** Whether a card is taken and still in view, so will not count again yet. */
  holding(name: string): boolean;
  /** New thresholds from the next frame on, keeping what it holds. */
  setOptions(options: TrackerOptions): void;
}

export function createTracker(
  initial: TrackerOptions = TRACKING.careful,
): Tracker {
  let options = initial;
  const seen = new Map<string, Seen>();
  return {
    frame(names, now = performance.now()) {
      const here = new Set(names);
      const taken: string[] = [];
      for (const name of here) {
        const s = seen.get(name) ?? {
          streak: 0,
          missed: 0,
          lastSeen: now,
          taken: false,
        };
        s.streak += 1;
        s.missed = 0;
        s.lastSeen = now;
        if (!s.taken && s.streak >= options.confirm) {
          s.taken = true;
          taken.push(name);
        }
        seen.set(name, s);
      }
      for (const [name, s] of seen) {
        if (here.has(name)) continue;
        s.streak = 0;
        s.missed += 1;
        const gone =
          s.missed >= options.clear && now - s.lastSeen >= options.clearMs;
        if (!s.taken || gone) seen.delete(name);
      }
      return taken;
    },
    holding(name) {
      return seen.get(name)?.taken ?? false;
    },
    setOptions(next) {
      options = next;
    },
  };
}
