# gitaxian-probe-hash

Card scanning without a model: find the card's outline in the frame, hash the whole card flattened out of it, and look the hash up among every paper printing's. It is the probe's first reader, with Delver behind it for the frames it cannot settle ([ADR-0044](../../../docs/adr/0044-the-probe-reads-a-card-by-its-hash-first-and-asks-delver-only-when-that-cannot-say.md)). It has no dependencies and builds for wasm32, so the index builder and the browser hash a card with the same code.

It is not wired into Curator yet. What exists is the reader, its index builder (`../index`, binary `probe-index`) and the bench below.

## How it reads a frame

1. **Tracking.** If the last frame was a card, hash the same outline again. If it is still that card, that is the answer, and no detection runs.
2. **Detection** (`detect.rs`) works on a copy of the frame at most 320 px on its long side:
   - Sobel on whichever colour channel changes most;
   - a Hough transform over lines within 25° of horizontal or vertical, each edge pixel voting within 3° of its own gradient;
   - every pair of horizontals with every pair of verticals, kept if it is card-proportioned, at least 3% of the frame, and backed by edge pixels along at least 35% of every side.
3. **Hash** (`phash.rs`): the card's grey image inside its border, projected onto a 64x64 grid from the pyramid level where the card is about 192 px long. Then the DCT, the 16x16 low frequencies, and one bit per coefficient, set when it is above the median. That gives 256 bits. It hashes both ways up the outline can be.
4. **Lookup** (`index.rs`): Hamming distance against every hash, keeping the nearest and the nearest of any other card. A card is at most 48 bits away and at least 16 nearer than any other card; a tracked one at most 56 and 10.
5. **Refinement**, only when nothing passes: each side of the likeliest three outlines is nudged along its normal, and the nudge kept when it hashes nearer the 20 nearest cards. That is three passes at halving steps. It is what lets a detection off by a Hough bin still match.
6. **Printing** (`scan.rs`, `Pick`):
   - The candidates are every printing of the same painting (Scryfall's `illustration_id`), nearest first. The remembered set, the one the last card counted came from, narrows them.
   - One is named only when it is 16 bits nearer than the next.
   - Otherwise the answer is the list: one set with several numbers, or several sets, and the caller asks.

## The index

`probe-index OUT` reads Scryfall's default-cards bulk file and hashes every paper printing's `small` image, or each face's for a card with two. It leaves out tokens, emblems and art-series cards. Images are cached in `~/.cache/gitaxian-probe-index`.

Measured on luna, 2027-01-01:
- The first build downloaded 105,837 images in 18 minutes, at 98 a second.
- A rebuild from the cache takes 2.5 to 3.5 minutes, depending on load.
- The index holds 35,062 names, 103,259 distinct hashes and 105,837 printings, in 7.5 MB.

The site reads the index `index.json` pins: a blob in the public archive `ghcr.io/cramt/delver-x`, tagged `probe-index-<built>-<first 12 hex of its sha256>`, which the Curator worker pipes by digest as it does Delver's files. Nothing rebuilds it on a schedule yet, so a printing newer than `built` is not in it, and the hash reader reports such a card as unsure, leaving it to Delver. To publish a new one, after `oras login ghcr.io`:

```sh
cargo run --release -p gitaxian-probe-index -- cards.gphi
oras push ghcr.io/cramt/delver-x:probe-index-<YYYYMMDD>-<12 hex> cards.gphi:application/octet-stream
```

Then write its sha256, tag, date and printing count into `index.json`.

`small` is 146x204 and hashes within 4 to 12 bits of `large` for the same card, against 96 or more for another card (`examples/hash_jpeg.rs`). So `normal`, eight times the download, would add nothing.

## Measured

`cargo run --release -p gitaxian-probe-hash --example bench -- INDEX engine/.fixtures [SET]`.

The bench uses the six fixture frames. Each is run as framed, and harmed ten ways:
- tilted 8° and −17°;
- upside down;
- sideways, in a portrait frame;
- in perspective;
- at a third of the size;
- dark and noisy;
- with glare;
- blurred;
- with a thumb over it.

Each frame is scanned cold, then again as the next frame of a feed. Three frames with no card in them (a bare table, colour noise, a checkerboard) must come back as no card.

Against the full index, 2027-01-01:

| | |
|---|---|
| Card name | **65/66** right, **0** wrong. The one miss is Thoughtseize with a thumb over it, which comes back unsure (50 bits, 26 margin). |
| Printing, no remembered set | **10** exact (all Thoughtseize), **0** wrong. The other 55 decline with a list that holds the right printing: 8 long at the median, 21 at most. |
| Printing, remembered set `lea` | all 30 Alpha frames exact (lotus, counterspell, swords). |
| No card in frame | 0 cards invented: 1 nothing card-shaped, 2 unsure. |
| Next frame of the same card | tracked 65 of 65 times. |

Time per frame, natively on luna:

| Load average | Cold frame | Tracked frame |
|---|---|---|
| About 12 | 60 to 100 ms, 300 to 600 ms when refinement runs | 19 to 20 ms |
| 22 | median 133 ms, p90 708 ms | median 27 ms |

Both are one thread.

In wasm, the bindings Curator's worker runs (`bindgen/src/hash.rs`) were timed in Node, which uses Chrome's engine, on the same 66 frames with the load average at about 20, on 2027-01-02:

| | Cold frame | Next frame |
|---|---|---|
| wasm (`hash/bench-wasm.mjs`) | median 398 ms, p90 1034 ms, max 2155 ms | median 52 ms |
| native, same hour | 0.1 to 1.6 s | 28 to 135 ms |

The two give the same answers: 65 named, none wrong, the same printings named and declined. Parsing the 7.5 MB index takes 176 ms. Under this load wasm runs 1 to 1.5 times native. A phone has not been measured yet; Curator's live scan shows the time per frame.

```sh
BENCH_DUMP=DIR cargo run --release -p gitaxian-probe-hash --example bench -- INDEX engine/.fixtures
node hash/bench-wasm.mjs INDEX DIR   # after the web app's scripts/build-probe.mjs
```

The fixtures are Scryfall's own scans, so the index holds the very image each one was cut from. The harms are what make this a bench at all, and real phone photos of real cards are the test that counts: sleeves, foils, glare from a lamp, a hand's shadow.

`tests/scan.rs` checks the same properties on cards it draws itself, so it needs no images and no index: the outline, the hash, tracking, no invented cards, and no guessed printings.
