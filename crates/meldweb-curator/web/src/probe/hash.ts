import probe from "virtual:gitaxian-probe";
import { useEffect, useState } from "react";

/**
 * The hash reader (ADR-0044): the card in a frame by a perceptual hash of the
 * whole card, against an index of every paper printing. It runs on every
 * frame, and Delver only on the frames it cannot settle.
 */

/** Whether this build has an index to read with. */
export const hashAvailable = probe?.hashIndex != null;

export interface HashPrinting {
  scryfall_id: string;
  /** Scryfall's set code, lowercase. */
  set: string;
  number: string;
}

/** Which printing the frame says it is, and no more. */
export type HashPick =
  | { kind: "one"; printing: HashPrinting }
  /** One set, several collector numbers with this image. */
  | { kind: "in_set"; set: string; printings: HashPrinting[] }
  /** Several sets share the image: ask, never guess. Nearest first. */
  | { kind: "undecided"; printings: HashPrinting[] };

export type HashRead =
  | { kind: "nothing" }
  /** Card-shaped, but its hash is no card's, or near two. */
  | { kind: "unsure"; corners: number[]; nearest: string; distance: number }
  | {
      kind: "card";
      name: string;
      corners: number[];
      distance: number;
      margin: number;
      tracked: boolean;
      printing: HashPick;
    };

export type ToHashWorker =
  | { type: "open" }
  | { type: "forget" }
  | {
      type: "read";
      id: number;
      rgba: ArrayBuffer;
      width: number;
      height: number;
      set: string | null;
    };

export type FromHashWorker =
  | { type: "opened"; printings: number }
  | { type: "read"; id: number; json: string }
  | { type: "failed"; id: number | null; message: string };

export interface HashReader {
  readonly printings: number;
  /**
   * The card in `frame`, whose pixels are handed to the worker: it is empty
   * afterwards. `set`, the set of the last card counted, settles printings
   * the frame cannot tell apart.
   */
  read(frame: ImageData, set: string | null): Promise<HashRead>;
  /** A new feed: the next frame looks for the card afresh. */
  forget(): void;
}

let opening: Promise<HashReader> | null = null;

/** The page's hash reader, opened once and kept: its index is 7.5 MB. */
export function openHashReader(): Promise<HashReader> {
  if (!hashAvailable)
    return Promise.reject(new Error("this build has no hash index"));
  opening ??= new Promise<HashReader>((resolve, reject) => {
    const worker = new Worker(new URL("./hash.worker.ts", import.meta.url), {
      type: "module",
    });
    const waiting = new Map<
      number,
      { resolve: (r: HashRead) => void; reject: (e: Error) => void }
    >();
    let next = 0;
    const send = (m: ToHashWorker, transfer: Transferable[] = []) =>
      worker.postMessage(m, transfer);
    worker.onmessage = ({ data }: MessageEvent<FromHashWorker>) => {
      switch (data.type) {
        case "opened":
          resolve({
            printings: data.printings,
            read(frame, set) {
              next += 1;
              const id = next;
              return new Promise((resolve, reject) => {
                waiting.set(id, { resolve, reject });
                const { buffer } = frame.data;
                send(
                  {
                    type: "read",
                    id,
                    rgba: buffer as ArrayBuffer,
                    width: frame.width,
                    height: frame.height,
                    set,
                  },
                  [buffer as ArrayBuffer],
                );
              });
            },
            forget: () => send({ type: "forget" }),
          });
          return;
        case "read": {
          const w = waiting.get(data.id);
          waiting.delete(data.id);
          w?.resolve(JSON.parse(data.json) as HashRead);
          return;
        }
        case "failed": {
          if (data.id === null) {
            opening = null;
            worker.terminate();
            reject(new Error(data.message));
            return;
          }
          const w = waiting.get(data.id);
          waiting.delete(data.id);
          w?.reject(new Error(data.message));
        }
      }
    };
    send({ type: "open" });
  });
  return opening;
}

export type HashBoot =
  | { phase: "off" }
  | { phase: "opening" }
  | { phase: "ready"; reader: HashReader }
  | { phase: "failed"; message: string };

/** The page's hash reader, opened on mount, or off when the build has no index. */
export function useHashReader(): HashBoot {
  const [boot, setBoot] = useState<HashBoot>(
    hashAvailable ? { phase: "opening" } : { phase: "off" },
  );
  useEffect(() => {
    if (!hashAvailable) return;
    let live = true;
    openHashReader().then(
      (reader) => live && setBoot({ phase: "ready", reader }),
      (e: unknown) =>
        live &&
        setBoot({
          phase: "failed",
          message: e instanceof Error ? e.message : String(e),
        }),
    );
    return () => {
      live = false;
    };
  }, []);
  return boot;
}
