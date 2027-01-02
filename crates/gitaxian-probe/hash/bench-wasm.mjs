// The bench's frames read by the wasm build, in V8 as a browser runs it, to
// time what a phone's worker pays rather than what a native build does:
//
//   BENCH_DUMP=DIR cargo run --release -p gitaxian-probe-hash --example bench -- INDEX engine/.fixtures
//   node hash/bench-wasm.mjs INDEX DIR
//
// after the bindings are built (the web app's scripts/build-probe.mjs).
import { readdirSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import init, {
  HashReader,
} from "../target/meldweb/pkg/gitaxian_probe_bindgen.js";

const [indexPath, dir] = process.argv.slice(2);
const pkg = fileURLToPath(
  new URL("../target/meldweb/pkg/gitaxian_probe_bindgen_bg.wasm", import.meta.url),
);
await init({ module_or_path: readFileSync(pkg) });

let t = performance.now();
const reader = new HashReader(readFileSync(indexPath));
console.log(
  `index: ${reader.printings} printings, parsed in ${Math.round(performance.now() - t)} ms`,
);

const cold = [];
const tracked = [];
for (const file of readdirSync(dir).filter((f) => f.endsWith(".rgba")).sort()) {
  const bytes = readFileSync(`${dir}/${file}`);
  const view = new DataView(bytes.buffer, bytes.byteOffset);
  const [w, h] = [view.getUint32(0, true), view.getUint32(4, true)];
  const rgba = bytes.subarray(8);
  reader.forget();
  t = performance.now();
  const read = JSON.parse(reader.read(rgba, w, h));
  const c = performance.now() - t;
  t = performance.now();
  reader.read(rgba, w, h);
  const k = performance.now() - t;
  cold.push(c);
  tracked.push(k);
  const said =
    read.kind === "card"
      ? `${read.name} (${read.printing.kind}, d=${read.distance})`
      : read.kind;
  console.log(`${file.padEnd(36)} ${w}x${h} cold ${c.toFixed(0).padStart(4)} ms  next ${k.toFixed(0).padStart(3)} ms  ${said}`);
}
const pct = (xs, p) => [...xs].sort((a, b) => a - b)[Math.floor((xs.length - 1) * p)].toFixed(0);
console.log(
  `cold median ${pct(cold, 0.5)} ms, p90 ${pct(cold, 0.9)}, max ${pct(cold, 1)}; ` +
    `next frame median ${pct(tracked, 0.5)} ms, max ${pct(tracked, 1)}`,
);
