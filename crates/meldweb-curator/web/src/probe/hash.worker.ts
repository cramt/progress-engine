// The hash reader off the page's thread: a frame's read is synchronous and
// takes tens of milliseconds, a few hundred when it has to hunt for the card.

import type { HashReaderHandle } from "virtual:gitaxian-probe";
import probe from "virtual:gitaxian-probe";
import type { FromHashWorker, ToHashWorker } from "./hash";

let reader: HashReaderHandle | null = null;

const post = (m: FromHashWorker) => self.postMessage(m);

self.addEventListener(
  "message",
  async ({ data }: MessageEvent<ToHashWorker>) => {
    try {
      switch (data.type) {
        case "open": {
          if (!probe?.hashIndex)
            throw new Error("this build has no hash index");
          await probe.init();
          const response = await fetch(probe.hashIndex);
          if (!response.ok)
            throw new Error(`the index answered ${response.status}`);
          reader = new probe.HashReader(
            new Uint8Array(await response.arrayBuffer()),
          );
          post({ type: "opened", printings: reader.printings });
          return;
        }
        case "forget":
          reader?.forget();
          return;
        case "read": {
          if (!reader) throw new Error("the hash reader is not open");
          const rgba = new Uint8Array(data.rgba);
          const json = reader.read(rgba, data.width, data.height, data.set);
          post({ type: "read", id: data.id, json });
          return;
        }
      }
    } catch (e) {
      post({
        type: "failed",
        id: data.type === "read" ? data.id : null,
        message: e instanceof Error ? e.message : String(e),
      });
    }
  },
);
