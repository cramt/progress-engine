import { createReadStream, readFileSync, statSync } from "node:fs";
import { tanstackRouter } from "@tanstack/router-plugin/vite";
import react from "@vitejs/plugin-react";
import { defineConfig, type Plugin } from "vite";
import { buildProbe, probeOut, probePin } from "./scripts/build-probe.mjs";
import { buildWasm, watched } from "./scripts/build-wasm.mjs";
import { devAuth, devGitRelay } from "./scripts/dev-auth.ts";

// Rebuilds the parser whenever its Rust changes, so `pnpm dev` is the only
// command a session needs. A failed build keeps the last good package and
// prints cargo's error, rather than taking the dev server down with it.
function decklistWasm(): Plugin {
  return {
    name: "meldweb-decklist-wasm",
    apply: "serve",
    buildStart() {
      buildWasm();
    },
    configureServer(server) {
      server.watcher.add(watched);
      server.watcher.on("change", (file) => {
        if (!file.endsWith(".rs")) return;
        try {
          buildWasm();
          server.ws.send({ type: "full-reload" });
        } catch {
          // cargo already printed why
        }
      });
    },
  };
}

const PROBE = "virtual:gitaxian-probe";
// Each engine file by its digest: the worker pipes `<sha256>` from the archive
// on ghcr.io, and the dev server serves `<name>` from the probe's target dir.
// The scanner boots whichever model is picked (src/probe/models.ts), so every
// tier's is listed; a page fetches only the ones it boots.
const PROBE_BASE = "/gitaxian-probe/";
const PROBE_FILES = Object.fromEntries(
  [
    ...probePin.engine,
    ...Object.values(probePin.tiers).flatMap((t) => t.model),
  ].map((f) => [f.name, `${PROBE_BASE}${f.sha256}/${f.name}`]),
);
// The hash reader's index (ADR-0044), which `probe-index` builds from
// Scryfall's images. A build fetches the one crates/gitaxian-probe/hash/index.json
// pins, a blob in the same ghcr.io archive the worker pipes by digest. The dev
// server has no pipe to ghcr.io, so it serves the file MELDWEB_PROBE_INDEX
// names, and without one scans with Delver alone.
const hashPin = JSON.parse(
  readFileSync(
    new URL("../../gitaxian-probe/hash/index.json", import.meta.url),
    "utf8",
  ),
) as { name: string; sha256: string };
const HASH_INDEX_DEV = "/gitaxian-probe-index/cards.gphi";
const hashIndexFile = process.env.MELDWEB_PROBE_INDEX;

const TYPES: Record<string, string> = {
  ".js": "text/javascript",
  ".wasm": "application/wasm",
  ".txt": "text/plain",
};

// The engine's thread pool needs SharedArrayBuffer, so every page is
// cross-origin isolated. `require-corp` rather than `credentialless`, which
// would spare every <img> its `crossOrigin`, because Firefox for Android and
// Safari never shipped `credentialless` and the scanner is for phones. So a
// cross-origin image must load in CORS mode, which Scryfall's CDN allows, and
// src/crossOrigin.test.ts fails on an <img> without it.
const ISOLATION = {
  "Cross-Origin-Opener-Policy": "same-origin",
  "Cross-Origin-Embedder-Policy": "require-corp",
};

// Gitaxian Probe's card scanner. `virtual:gitaxian-probe` is the probe's
// JavaScript API, in every site build and in `MELDWEB_PROBE=1 pnpm dev`, and
// `null` in plain `pnpm dev` and in tests. The site never carries Delver X's
// engine files: the page asks for each by the digest the pin gives it, and the
// worker pipes it from the archive on ghcr.io (worker/src/probe.ts). The dev
// server serves them from the probe's target dir instead.
// Set by gitaxianProbe's config hook, and read by probeModule in the page's
// build and in each worker's, which Vite builds with a plugin list of its own.
let enabled = false;
let building = false;

/** `virtual:gitaxian-probe` itself, for the page and its workers. */
function probeModule(): Plugin {
  return {
    name: "meldweb-gitaxian-probe-module",
    resolveId(id) {
      return id === PROBE ? `\0${PROBE}` : undefined;
    },
    load(id) {
      if (id !== `\0${PROBE}`) return;
      if (!enabled) return "export default null;";
      return [
        `import init, { HashReader, Scanner } from ${JSON.stringify(`/@fs${probeOut.glue}`)};`,
        `export default { init, Scanner, HashReader, base: ${JSON.stringify(PROBE_BASE)}, files: ${JSON.stringify(PROBE_FILES)}, hashIndex: ${JSON.stringify(building ? `${PROBE_BASE}${hashPin.sha256}/${hashPin.name}` : hashIndexFile ? HASH_INDEX_DEV : null)} };`,
      ].join("\n");
    },
  };
}

function gitaxianProbe(): Plugin {
  return {
    name: "meldweb-gitaxian-probe",
    config(_, { command, mode }) {
      building = command === "build";
      enabled =
        mode !== "test" && (building || process.env.MELDWEB_PROBE === "1");
    },
    buildStart() {
      if (enabled) buildProbe({ assets: !building });
    },
    generateBundle() {
      // Cloudflare's static assets read their response headers from here.
      this.emitFile({
        type: "asset",
        fileName: "_headers",
        source: `/*\n${Object.entries(ISOLATION)
          .map(([k, v]) => `  ${k}: ${v}\n`)
          .join("")}`,
      });
    },
    configureServer(server) {
      // Isolated with the scanner or without it, as the site always is.
      server.middlewares.use((_req, res, next) => {
        for (const [k, v] of Object.entries(ISOLATION)) res.setHeader(k, v);
        next();
      });
      if (!enabled) return;
      if (hashIndexFile)
        server.middlewares.use(HASH_INDEX_DEV, (_req, res) => {
          res.setHeader("Content-Type", "application/octet-stream");
          res.setHeader("Content-Length", statSync(hashIndexFile).size);
          createReadStream(hashIndexFile).pipe(res);
        });
      server.middlewares.use(PROBE_BASE, (req, res, next) => {
        const path = (req.url ?? "").split("?")[0] ?? "";
        const name = /^\/[0-9a-f]{64}\/([\w.-]+)$/.exec(path)?.[1];
        if (!name) return next();
        const file = `${probeOut.assets}${name}`;
        let size: number;
        try {
          size = statSync(file).size;
        } catch {
          return next();
        }
        const ext = name.slice(name.lastIndexOf("."));
        res.setHeader("Content-Type", TYPES[ext] ?? "application/octet-stream");
        res.setHeader("Content-Length", size);
        createReadStream(file).pipe(res);
      });
    },
  };
}

// The splash's spinner is src/ui/suture.svg, inlined where index.html says
// `<!--suture-->` so it paints before any JavaScript, and imported by
// src/ui/Loading.tsx, which draws the same thing once React is up.
function sutureSplash(): Plugin {
  const svg = readFileSync(
    new URL("./src/ui/suture.svg", import.meta.url),
    "utf8",
  );
  return {
    name: "progress-engine-suture",
    transformIndexHtml: (html) => html.replace("<!--suture-->", svg.trim()),
  };
}

export default defineConfig({
  // The copy of Scryfall's worker imports the wasm as a module.
  // The hash reader's worker imports the probe too.
  worker: { format: "es", plugins: () => [probeModule()] },
  plugins: [
    sutureSplash(),
    devGitRelay(),
    devAuth(),
    gitaxianProbe(),
    probeModule(),
    decklistWasm(),
    tanstackRouter({ target: "react", autoCodeSplitting: true }),
    react(),
  ],
});
