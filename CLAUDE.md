# progress-engine

Several products, one workspace. Read NAMES_FOR_FUTURE.md for why they are named
what they are and where a fourth would go.

**Ichormoon Gauntlet** (`crates/ichormoon-gauntlet/`, binary `gauntlet`) is what
most of this file is about: a Magic: The Gathering draw-probability engine. It
answers *how often does this deck do this by turn N* by exact enumeration, with
a sampling engine alongside as a cross-checking oracle.

**Gitaxian Probe** (`crates/gitaxian-probe/`) is card scanning - a host for
Delver X's downloaded recognition engine, with two execution models: natively
inside a deno_core sandbox, and on the web as a sidecar the browser runs
itself. Its second reader, `gitaxian-probe-hash`, reads a card with no model, by
a perceptual hash of the whole card looked up in an index of every paper
printing that `probe-index` builds from Scryfall's images; it is to run on every
frame, with Delver only for the frames it cannot settle (ADR-0044). Curator's
live scan runs it in a worker, every site build reading the index
`hash/index.json` pins from the same ghcr.io archive, and `pnpm dev` the file
`MELDWEB_PROBE_INDEX` names, scanning with Delver alone without one. It is a **cargo workspace of its own**, outside Gauntlet's, so `cargo`
at the root does not build it; the flake builds and checks all of it, the
prebuilt V8 its native host links fetched by hash. Its engine README
and FINDINGS.md are the authority on it, and the notes below about decks,
criteria and the two engines do not apply to it.

**Meldweb Curator** (`crates/meldweb-curator/`) is the deck editor. What the
site serves calls itself Progress Engine, in surgical metal over flesh, and the
repo keeps the card names (ADR-0042). In it, a
`.deck.toml` in a git repo is the deck, and saving is a commit. Each deck is
its own line of history, the branch `decks/<stem>/main` holding
`<stem>.deck.toml` and its criteria, while `main` holds the rest; a fork's
line starts on a commit of its parent, which is how the parent is known
(repo version 2, ADR-0041, migrated from version 1 in Rust by
`meldweb-wasm`'s `layout`, the same commits in every browser). A deck forked
from another player's public repo (Fork a deck from…, by login or git URL)
fetches that deck's line alone, keeping their commits and authors, and
follows it in `meldweb.toml`'s `[upstream.<stem>]` to take their later
changes as a merge (`meldweb-wasm`'s `upstream`). The same repo's
`collection.toml` is what the user owns, each copy in one place (a binder, a
box, a deck), edited at `/collection` and saved the same way (ADR-0023); `/wanted` is
`wanted.toml`, the cards wanted by hand, above what the decks hold that the
collection lacks, worked out in Rust (ADR-0034); `/trade?with=<login>` is what
another player's public `mtg` repo holds of that list or of one deck
(`&deck=`), by their places
(ADR-0035). A deck's Sourcing view says where each card comes from (owned,
another printing, a friend in `meldweb.toml`, to get) and its Build view is
the deck's place against its list, with the collection moves to fix it
(ADR-0036). A deck's picker beside its name lists its branches and
snapshots; a branch (`?branch=`) saves by itself and merges into the deck's
`main`, the only branch Build, Sourcing, proxies and the collection read,
with every merge decision in Rust (`meldweb-wasm`'s `branches`, ADR-0041); a
card's blame (its menu, its details and the Blame view, `?view=blame`, at
`?at=` too) is `meldweb-wasm`'s `blame`, following the card through merges
and forks by `chip-decklist`'s diff pairing. A deck's Proxies… button is Phyrexian Metamorph's sheet, made
in the browser, and `/cards` edits and prints Mirage Mockery's custom cards,
`cards/*.card.toml` in the same repo, through its own wasm, `mockery-wasm`
(ADR-0040). The repo is a bare git repo in the browser's OPFS (ADR-0041),
made empty on the first visit with no login: `meldweb-git`
(`crates/meldweb-curator/git/`) reads and writes its loose objects, and
`meldweb-wasm`'s `GitRepo` runs it in a worker (`web/src/repo/`), every page
going through one `Repo` interface (`web/src/repo/api.ts`). Settings sets the
commits' author for this browser and exports or imports the repo as a zip
that `git clone` reads once unzipped. The repo may have one remote, `origin`
in its `config`: settings adds it on GitHub (the App's login and the `mtg`
onboarding moved there), and `web/src/remote/` syncs with it on open, on
focus and after saves, over git's smart HTTP protocol, which `meldweb-git`
speaks as pure functions over bytes and the worker's `/api/git/` relays to
an allowlist of hosts, never through a host's REST API. It is four
parts: `meldweb-wasm`, which is `chip-decklist` and the repo compiled for the browser;
`meldweb-git`; `web/`, a
Vite + React + TanStack Router app in the root pnpm workspace; and `worker/`, the
one Cloudflare Worker that serves the site and trades a GitHub login for tokens
without storing anything (CI deploys its code on every push to `main`; the domain and secret are `nix run .#infra -- apply`, an OpenTofu stack in `crates/meldweb-curator/infra/`).
Plain `pnpm dev` and every build keep the repo in the browser; nothing on the
default path reaches GitHub but a trade's or a friend's public collection,
and the remote once one is added (`pnpm dev` serves the relay too).
`VITE_MOCK_GITHUB=1 pnpm dev` runs the app against an in-page fake GitHub
instead (`=no-repo` or `=no-install` start at onboarding), so no worker or app is
needed; its repo is held in memory, seeded as a version-1 repo that migrates
as it opens. The GitHub REST client only finds the `mtg` repo, and the worker's login
is the remote's: `MELDWEB_DEV_AUTH=1 pnpm dev` runs the worker's auth routes inside Vite
on localhost:5173 with the client secret from 1Password
(`web/scripts/dev-auth.ts`). Card facts come
from the browser's own copy of Scryfall's bulk data, built and searched by
`meldweb-wasm` in a worker (`web/src/copy/`), with the API answering until it
is ready (ADR-0030). A deck
and the collection have a Scan button backed by Gitaxian Probe, the collection's
scanning continuously. Every site build carries it, and the whole site is
cross-origin isolated for it; the worker proxies Delver's engine files from the
archive on ghcr.io, so the site never holds them. Plain `pnpm dev` leaves it out
and `MELDWEB_PROBE=1 pnpm dev` builds it in;
[docs/research/probe-in-curator.md](docs/research/probe-in-curator.md) is how it works. Copy Archidekt's
editor before improving on it; [docs/research/archidekt-editor.md](docs/research/archidekt-editor.md)
is what that editor does and the order to build it in. The TypeScript never
reimplements what a decklist is: parsing, `commander` and `outside` come from
Rust, and `web/src/deck.gen.ts` is generated from the wire types
(`UPDATE_TS=1 cargo test -p meldweb-wasm`), with a test that fails when it is stale.

**Phyrexian Metamorph** (`crates/phyrexian-metamorph/`, binary `metamorph`) is
the proxy maker. `metamorph-sheet` lays card JPEGs out on paper with cut marks
and knows nothing else about Magic; `metamorph-cli` takes a list of printings,
or a `.deck.toml` with `--no-basics` and `--minus <collection.toml>`, and fetches
the images from Scryfall. What a deck still needs is `chip-decklist`'s
`supply`, as on Curator's Sourcing view, never a count of its own. Its README
holds the flags and the measured runs.

**Vivisurgeon's Insight** (`crates/vivisurgeons-insight/`, binary `insight`) is a
spike, not a product: a grammar that reads Oracle text into a typed ability
tree, and counts how much of Magic it covers. Its README holds the numbers and
the verdict. Chancellor of the Spires and Mirage Mockery depend on it, and
Gauntlet reaches it through Chancellor.

**Chancellor of the Spires** (`crates/chancellor-of-the-spires/`) is the rules
engine: the layer system (CR 613) over a battlefield state, and a game of
Commander as a typed Rust state machine that stops at every decision
(`game::Game`, `step(Answer) -> Decision`, ADR-0043), so far turns, priority,
land drops and basic lands' mana, with what is true now derived by ascent
from Insight's trees. Its `deckbuilding` judges a deck's cards against its
commanders' colour identity (CR 903.5c) under the rules a Rulebreaker
commander changes, read from the card by Insight and never kept by hand;
`gauntlet identity` prints that, and `scryfall check` reads it.
[docs/research/rules-engine.md](docs/research/rules-engine.md) is the plan. It
must build for `wasm32-unknown-unknown`, so ascent's `par` (rayon) is on only off wasm.
The Comprehensive Rules are pinned by hash in `crates/chancellor-of-the-spires/cr/pin.json`
and never committed. Cite a rule as "CR 613.4c" so `cr check` can resolve it,
and bump the pin only through `cr diff`'s worklist (that crate's README).

**Mirage Mockery** (`crates/mirage-mockery/`: `mockery-core`, the library
that builds for wasm, and `mockery-cli`, binary `mockery`) prints custom
cards: a `.card.toml` to a PNG or PDF, or a sheet to cut with Phyrexian
Metamorph's paper, gap, margin and cut-mark flags, through Typst compiled
in-process
([ADR-0039](docs/adr/0039-mockery-prints-custom-cards-and-never-a-real-one.md)).
Its sheet stays Typst's, not `metamorph-sheet`'s: that one embeds JPEGs, and
vector cards printed through it came out soft at twelve times the size. It warns where Insight cannot read the rules text. The
frame is its own. Scryfall's mana symbols are committed in `core/symbols/` and
compiled in by `build.rs`; `core/symbols/fetch.sh` refreshes them. The
flake's `wasm-libs` check builds `mockery-core` and Chancellor for wasm32, so
that claim cannot go stale.
[docs/research/mirage-mockery.md](docs/research/mirage-mockery.md) is the plan.

Gauntlet stands on **Reality Chip** (`crates/reality-chip/`), the shared core:
`chip-scryfall` (card index, query syntax), `chip-decklist` (Archidekt parsing)
and `chip-stats` (the hypergeometric walk, which knows nothing about Magic and
must stay that way). Gauntlet's own crates are `gauntlet-criteria` (the exact
engine behind an `Evaluator` trait), `gauntlet-toml` (the criteria format and
the only `impl Evaluator`, shared by both engines), `gauntlet-sim` (the
sampler) and `gauntlet-cli`. README's "Crate layout" says which crate may know
what; respect those boundaries.

## Read before changing behaviour

- **[VISION.md](VISION.md)** — the product authority. What the tool is, what it
  refuses to be, the two north-star questions, and the principles every design
  decision is judged against. Read it in full before adding a feature, changing
  what a number means, or deciding whether to refuse a question.
- **[HANDS.md](HANDS.md)** — eighteen worked hands as executable
  specification. Most are tests; each says whether it is. Reach for it when
  touching mana, land drops, zones, routing, mulligans, or query semantics: it
  is where "this hand should produce this number" is settled.
- **[README.md](README.md)** — the user-facing doc, and where tracked numbers
  live.
- **[NAMES_FOR_FUTURE.md](NAMES_FOR_FUTURE.md)** — the progress-engine family:
  which names are spent, which are banked, and the Scryfall art-tag rule a new
  one has to pass. Read it before naming a crate, a binary or a sibling repo.
- **[CONTEXT-MAP.md](CONTEXT-MAP.md)** and **[docs/adr/](docs/adr/)** — the
  glossary per product and the settled decisions, one per file. Use the
  glossary's words and don't re-suggest what an ADR settled. Both summarise
  VISION.md; where they disagree, VISION.md wins and they get fixed.

## Build and test

Plain `cargo` works: the workspace is every product above but Gitaxian Probe,
and `rust-toolchain.toml` picks the toolchain. Only a cargo
that reads that file has the wasm32 target, so `pnpm dev` and a wasm32 clippy
need the devshell; everything native builds with any cargo. The flake devshell (`nix develop`) carries the same toolchain plus
`jq`, `cargo-nextest` and the web app's node, pnpm, biome and wasm-bindgen, and
remains the CI path.

```
cargo test --all
cargo clippy --all-targets -- -D warnings
cargo fmt --all
cargo test -p gauntlet-sim --test acceptance <name>   # one test
cargo run --release -p gauntlet-cli -- test decks/lantern.deck.toml decks/lantern.criteria.toml --index decks/index.jsonl
python3 checker/compare.py   # independent Python Monte Carlo vs target/release/gauntlet; exits 1 on disagreement

# Meldweb Curator, inside `nix develop` (node, pnpm, biome and wasm-bindgen come from the flake)
pnpm install
pnpm dev      # rebuilds the wasm on every .rs save and reloads the page
pnpm check    # biome + tsc;  pnpm test: vitest;  pnpm build: the site
```

`checker/` must stay independent of the engine: write it from the README, HANDS.md
and the rules, never from `crates/`, or it checks nothing.

**Run `cargo fmt --all` before every commit**, and `pnpm fmt` when the web app
changed. CI is `nix flake check`, whose checks are fmt, clippy, test, build,
the Python checker, `cr-citations` (every "CR nnn.n" in the repo names a rule in the pinned CR), `meldweb-web` (biome, tsc, vitest and the site build,
against the crane-built wasm), `wasm-libs` (`mockery-core` and Chancellor built
for wasm32) and the probe's own fmt, clippy, test, web build and web check; a
fmt failure aborts the others, so an
unformatted commit reports red without ever having run the tests. This has
hidden broken clippy and tests across four commits before.

`meldweb-web`'s node_modules come from `cramt/pnpm2nix`, which fetches each
package by the integrity `pnpm-lock.yaml` records, so a lockfile change needs
no hash in flake.nix.

The probe builds from its own manifest - `cargo test --manifest-path
crates/gitaxian-probe/Cargo.toml --workspace` natively, and
`crates/gitaxian-probe/web-check/run.sh` (the flake's web check) for the web
host in headless Chromium. Plain cargo needs the network: V8 is a prebuilt
download, and `gitaxian-probe-assets` fetches Delver's engine at build time
against a hash pin, `assets/pin.json`, from the public archive on ghcr.io and
then from Delver, which serves only its current build (the engine README, *The
archive*). The flake fetches both by hash instead. Its native engine
tests skip when the upstream blobs or the card fixtures are missing: run them
with `PROBE_REQUIRE_ENGINE=1` before claiming its accuracy numbers, or a green
suite has checked nothing. The flake's `gitaxian-probe-test` sets it, and the
web check has no skip; it fails instead.

## Verifying a change

- **Observe it, then claim it.** Run the CLI and read the real output. A number
  is the deliverable, so "the tests pass" is not evidence that the number is
  right.
- **Measure on the real decks.** `decks/` holds two Commander lists,
  `lantern.deck.toml` and `loam.deck.toml`, with criteria files beside them. Report group
  counts, composition counts and wall times from a run rather than estimating
  them; `enumerations` in the JSON output carries them.
- **`decks/index.jsonl` carries all ten oracle tags**, so the committed
  criteria files answer against the committed index and a clone can reproduce
  every number in them: `gauntlet test decks/lantern.deck.toml
  decks/lantern.criteria.toml --index decks/index.jsonl`. It was built with
  `--from` and carried none until the `sync` in #59; if you rebuild it, check
  `provenance.index_updated_at` is a date rather than null before committing,
  because a tagless index makes `otag:tapland` and `otag:surveil` refuse and
  takes every mana and effect question with them. Scryfall card lookups go
  through `POST /cards/collection`, 75 identifiers per request.
- **A previously-exact number that moves needs a justification.** The repo's
  criteria files across both decks and both seats make a sweep you can diff
  before and after; do that and say what you found.
- **The two engines must agree.** Teaching the exact engine something means
  teaching `gauntlet-sim` the same thing. Agreement is asserted at three levels and is
  the acceptance test for touching the enumeration.

## Conventions

- Commit subjects are lowercase and make a claim about behaviour, not about
  code: `mana: a turn's lands are a budget, and the run names the line that
  spent them`.
- A policy the user declares — mulligan bottoming, selection routing, the land
  drop, which spells a line casts — is **one mechanism**: a declared priority
  over queries. Adding a fifth policy language is the failure VISION.md is
  written against.
- Any run whose numbers depended on a declared policy prints the policy it used.
