# A rules engine for Magic, and which Rust logic language runs in wasm

Question: should progress-engine build a game rules engine beside
Vivisurgeon's Insight, and if part of it is logic programming, which Rust
option still compiles to `wasm32-unknown-unknown`, so it can run in Meldweb's
browser build the way `meldweb-wasm` does?

**Answer.** Arena already runs this architecture. Its Game Rules Engine
(GRE) is C++ plus CLIPS, a forward-chaining rule language, and its Game Rules
Parser, a Python tool, turns a card's rules text into CLIPS rules and gets
"80% or so" of new cards working with no hand work
([Werner, 2023](https://magic.wizards.com/en/news/mtg-arena/on-whiteboards-naps-and-living-breakthrough)).
That is Insight's pipeline, shipped. It raises the one design decision that
matters (*Cards as rules, or abilities as data*). We recommend abilities as
data: Insight's typed nodes become facts, and one fixed set of general rules,
written in **ascent** and compiled with the engine, interprets them. Ascent
builds and runs under wasm, has stratified negation, aggregation and
lattices, and keeps Rust types in its relations. The game itself is a typed
Rust state machine, not Datalog, because Magic is Turing complete. Recompute
characteristics from scratch, gated by a version counter that only
characteristic-changing facts bump. Salsa adds nothing a game needs and
loses in search.

Measured on 2026-10-13, rustc 1.98.0, release builds with LTO, the toys in
`/tmp/logic-wasm*` (not in the repo). Wasm runs are `wasm32-unknown-unknown`
bound by wasm-bindgen 0.2.126 and run in Node 24.19.0. Times are the mean of
20 runs after a warm-up, unless the table says otherwise.

## What Arena does

From two first-party dev blogs and Decked Out EDH's interview with Arena's
Game Director ([video](https://www.youtube.com/watch?v=PeI0TTUMWXU); the
engine part runs from 37:20 to 52:00).

- **The GRE is C++ and CLIPS, and it knows no cards.** It knows priority,
  phases, casting and the like. It writes out the actions or choices that
  are pending, then "naps". Card-specific CLIPS rules edit that list,
  removing, adding or swapping entries, and the GRE carries out what is left
  without knowing which rules touched it
  ([Werner](https://magic.wizards.com/en/news/mtg-arena/on-whiteboards-naps-and-living-breakthrough)).
  In the interview, CLIPS is "some of the heart of how the rules engine ends
  up processing Magic game states" (38:56), one of "eight to 10 languages"
  running on Arena (38:05).
- **Cards are compiled into rules.** The Game Rules Parser, in Python, turns
  English rules text into CLIPS. About 80% of new cards work automatically;
  the rest need the parser extended. Living Breakthrough needed four new
  generated rules and a change to the client protocol
  ([Werner](https://magic.wizards.com/en/news/mtg-arena/on-whiteboards-naps-and-living-breakthrough)).
- **Tests are rules questions with one right answer.** They are scripted,
  text-only games run without a client
  ([Werner](https://magic.wizards.com/en/news/mtg-arena/on-whiteboards-naps-and-living-breakthrough)),
  over 3,000 of them by 2023
  ([Adams, 2023](https://magic.wizards.com/en/news/mtg-arena/why-i-decided-not-to-do-emrakul-and-how-we-shipped-it-anyway)).
  Rules "are actually pretty easy to regression test" (48:31). Correctness
  is combinatorial, with interactions among three, four or five cards
  (44:55).
- **Breakage happens far from the change.** The Ninja's Kunai bug turned a
  change into a week of turn-two wins. Arena has since built tools that show
  whether a change touched "weird reaches of the world" it had no reason to
  (between 44:55 and 48:21). That is the idea behind Insight's `snapshot/`.
- **Each match is its own GRE process.** A match controller starts one per
  game and handles 100 to 200 players (43:59).
- **Autotap is pathfinding,** with A* over graphs of billions to trillions
  of nodes (39:33).
- **Mindslaver effects touched every action in the game.** Emrakul, the
  Promised End was Arena's costliest single card, larger than either earlier
  remastered set
  ([Adams](https://magic.wizards.com/en/news/mtg-arena/why-i-decided-not-to-do-emrakul-and-how-we-shipped-it-anyway)).

CLIPS itself was developed at NASA's Johnson Space Center from 1985 to 1996.
It is written in C and has been public domain since 1996
([clipsrules.net](https://www.clipsrules.net/)). Its rules act "like
WHENEVER-THEN statements": the inference engine keeps track of every rule
whose conditions hold, fires one, and repeats until none apply, and its
matching is a Rete network
([Basic Programming Guide 6.4.2](https://www.clipsrules.net/documentation/v642/bpg642.pdf), §2.5 and §9).

**Arena's 80% is not Insight's 85.6%.** Arena's number is new cards that
*play correctly* on top of years of engine rules. Insight's 85.6% of
abilities is a typed tree that nothing executes yet. They measure different
things, so neither says one is ahead of the other.

## Cards as rules, or abilities as data

This is the central decision, and it chooses the engine.

**(a) Cards compiled into rules, Arena's way.** Each card's text becomes
rules. That needs a logic engine that takes rules at run time: CLIPS,
Scryer Prolog, egglog, or ascent-interpreter. Rules are strings or untyped
terms, so the AST's types end at the boundary.

**(b) Abilities as data.** Insight's nodes become facts, and one fixed set of
general rules interprets them. For example, a modifier node in layer 7c
applies its +N/+N to every object its filter matches. The rules are known
when rustc runs, so compile-time engines (ascent, crepe) work, and relations
hold the AST's own enums.

The toys below are already (b). A layer-4 effect is the fact
`l4(id, timestamp, filter, adds)`. The same three rules (dependency, order,
application) handle any number of such effects, whatever card they came
from:

```rust
dep(b, a) <-- l4(b, _, filt, _), l4(a, _, _, adds), if a != b && filt == adds;   // CR 613.8a
before(a, b) <-- dep(b, a);
before(a, b) <-- l4(a, ta, _, _), l4(b, tb, _, _), if ta < tb, !dep(a, b), !dep(b, a);
pos(e, n) <-- l4(e, _, _, _), agg n = count() in before(_, e);
has_type(s + 1, o, *adds) <-- pos(e, s), l4(e, _, filt, adds), has_type(s, o, filt);
```

We recommend (b). It fits Insight's typed tree, it keeps
*Make Invalid States Unrepresentable*, and it puts the cost of a new kind
of node in one general rule rather than in every card that uses it. That is
the same bet Insight made with its grammar. Arena's cost shows up as the
20% of cards that need the parser extended. Ours will show up as nodes that
need a new general rule.

## The toy

CR 613 in miniature, the same in every candidate. Objects 0..n start 2/2;
even ids are creatures, odd ids artifacts. In layer 4, A (timestamp 2) makes
each artifact a creature in addition, and B (timestamp 1) makes each creature
a Zombie in addition. B depends on A, because applying A changes what B
applies to
([CR 613.8a](https://magic.wizards.com/en/rules)), so A applies first despite
its later timestamp (CR 613.8b), and every object ends a Zombie creature.
Timestamp order alone (CR 613.7) would leave the odd ids without Zombie. In
layer 7b, setter k makes object 7k mod n base 0/1, and the latest one wins.
In layer 7c, m anthems each give every creature +1/+1. The answer for
n=1000, m=100, s=98 is `creatures=1000 zombies=1000 sum_p=101804
sum_t=101902`. Every engine below that ran gave exactly that, and so did a
plain Rust baseline.

## The candidates

| Option | Rules written as | Typed Rust values in relations | Negation / aggregation / lattices | Rules at run time | Last release | wasm32-unknown-unknown |
|---|---|---|---|---|---|---|
| [ascent](https://github.com/s-arash/ascent) 0.8.1 | `ascent!` proc macro | yes, any `Clone + Eq + Hash` | stratified / yes / yes | no | 2026-08-29 | **builds and runs**. It needs `default-features = false`, because the default `par` feature pulls in rayon. It has a `wasm-bindgen` feature and uses `web-time` for `Instant` ([Cargo.toml](https://github.com/s-arash/ascent/blob/master/ascent/Cargo.toml), [wasm-tests/](https://github.com/s-arash/ascent/tree/master/wasm-tests)) |
| [ascent-interpreter](https://crates.io/crates/ascent-interpreter) 0.1.5 | Ascent text, parsed at run time | no, a `Value` enum | stratified / yes / yes, plus retraction | **yes** | 2026-03-25 | **builds and runs**. Its JIT is x86-64 assembly, so wasm always interprets |
| [crepe](https://github.com/ekzhang/crepe) 0.2.0 | `crepe!` proc macro | relations must be `Copy` ([lib.rs](https://github.com/ekzhang/crepe/blob/master/src/lib.rs)) | stratified / **no** / no | no | 2025-12-14 | **builds and runs** |
| [datafrog](https://github.com/rust-lang/datafrog) 2.0.1 | joins written by hand in Rust (Polonius's engine) | yes | by hand | no | 2026-10-12 | **builds and runs**, with no dependencies |
| [egglog](https://github.com/egraphs-good/egglog) 3.0.0 | its own s-expression language | no | e-graphs and equality saturation, not layered Datalog | yes | 2026-08-19 | builds only with getrandom's `wasm_js` backend. Our run **panicked** under Node (`unreachable`); we didn't find out why. Upstream ships a [browser demo](https://egraphs-good.github.io/egglog/) |
| [scryer-prolog](https://github.com/mthom/scryer-prolog) 0.10.0 | Prolog, backward chaining | no | Prolog | yes | 2025-09-27 | builds only with `--no-default-features`, clang for `ring`'s C, and getrandom `wasm_js`. Our run hit "memory access out of bounds" under Node. Its README calls wasm support "basic" ([README](https://github.com/mthom/scryer-prolog#building-webassembly)) |
| CLIPS via [clips-bindings](https://github.com/exlee/clips-bindings) 0.1.2 | CLIPS | no | CLIPS | yes | 2026-10-05 | **fails**. Its build script panics with "CLIPS build is not configured for target OS unknown". It builds natively against CLIPS 6.4.2 source (nixpkgs `clips.src`) |
| [differential-dataflow](https://github.com/TimelyDataflow/differential-dataflow) 0.25.1 + timely 0.31 | dataflow operators in Rust | yes | iterate, reduce, retraction | no | 2026-07-15 | builds; a run was in progress at write-up and was **not measured** |
| [DDlog](https://github.com/vmware-archive/differential-datalog) | own language, compiled to Rust | yes | yes, incremental | no | archived 2023-07 | **dead**: the repository is archived |
| [Nemo](https://github.com/knowsys/nemo) | own Datalog dialect | no | stratified / yes / existential rules | yes | active (pushed 2026-10-12) | has a `nemo-wasm` crate and a [web app](https://tools.iccl.inf.tu-dresden.de/nemo/); **not measured** |
| [salsa](https://github.com/salsa-rs/salsa) 0.28.5 | memoised Rust functions, not Datalog | yes | n/a | n/a | 2026-09-24 | **builds and runs** (measured below) |
| Rete crates ([rete](https://crates.io/crates/rete) 0.0.1, 2020; [greynet](https://crates.io/crates/greynet) 0.11; [phronesis-rhai](https://crates.io/crates/phronesis-rhai)) | various | — | — | yes | — | **not measured**. None has the maintenance or adoption of the options above |

## Measurements

### The layers toy, once per run

| Engine | native n=1000 | native n=10000 | wasm n=1000 | wasm n=10000 | wasm-bindgen output | after `wasm-opt -Oz` | gzipped |
|---|---|---|---|---|---|---|---|
| plain Rust (the floor) | 0.004 ms | 0.021 ms | 0.019 ms | 0.103 ms | 24.9 kB | 17.7 kB | 8.1 kB |
| **ascent** | 1.04 ms | 5.70 ms | 1.40 ms | 5.27 ms | 161 kB | 114 kB | 34.2 kB |
| crepe | 1.22 ms | 13.97 ms | 4.00 ms | 18.26 ms | 139 kB | 118 kB | 30.7 kB |
| datafrog | 0.049 ms | 0.439 ms | 0.271 ms | 0.883 ms | 79.6 kB | 63.9 kB | 25.3 kB |
| ascent-interpreter | 12.9 ms | 111 ms | 10.4 ms | 71.9 ms | 1.32 MB | — | 376 kB (unoptimised) |
| scryer-prolog | 319 ms | 1,174 ms | failed | failed | — | — | — |

The ascent-interpreter and Scryer times are the mean of 5 runs and include
parsing. Scryer's also include building the machine and consulting the
facts. egglog never ran the toy; on a 1,000-edge transitive closure it took
883 ms natively.

Datafrog is fastest because the strata, the order and the counts are Rust
written by hand between its joins. Measured as a language it is "no
language": every rule is a join someone writes. Crepe can't count, so its
layer-4 order and anthem count come from Rust between two programs. Ascent
expresses the whole toy as rules.

### Incremental evaluation

The same ascent program grown into a game state: 300 objects and 30 effects
(two layer-4 effects, 14 targeted setters, 14 anthems), with +1/+1 counters
in layer 7c (CR 613.4c) and a tapped flag, which is not a characteristic
(CR 109.3). One from-scratch run costs 0.34–0.51 ms natively and 0.80 ms in
wasm.

Three changes. **Tap** an unrelated permanent: nothing about
characteristics moves. **Counter**: one +1/+1 counter, a local change.
**Humility**: a setter that makes every creature 1/1, a cascade.

| After | Salsa: `characteristics` re-ran | `creature_count` | `board_label` (reads only the count) | `attackers` (reads tapped) | Version-gated: layers re-ran |
|---|---|---|---|---|---|
| Tap | 0 | 0 | 0 | 1 | 0 |
| Counter | 1 | 1 | **0**: the count came out the same, so Salsa backdated it | 1 | 1 |
| Humility | 1 | 1 | 0 | 1 | 1 |

Salsa's field-level tracking and early cutoff work as documented. But for
one game, a version counter that only characteristic-changing facts bump
gives the same skips (no run on a tap) with no framework. A recompute costs
under a millisecond, and that is cheaper than a human ever clicks.

**Search is different.** Search here means AI, autotap and Gauntlet-style
sampling: 10,000 branches off one state, each with one change and then a
read of the characteristics.

| Strategy | native | wasm |
|---|---|---|
| `imbl` persistent state (O(1) fork) + from scratch | 0.45 ms per branch | 0.47 ms |
| `imbl` fork + version-gated (a tap reuses the parent's result) | **0.27 ms** | **0.31 ms** |
| one Salsa db, apply / read / undo / read | 0.69 ms | 1.25 ms |

Salsa can't fork. Setting an input "blocks until all other workers with
access to this storage have completed", and clones share that storage
([storage.rs, `cancel_others`](https://github.com/salsa-rs/salsa/blob/master/src/storage.rs)).
So the only way to search is to walk one database forward and back. An undo
is a new revision, even when it restores equal values, so it re-runs the
layers too. That is why Salsa is the slowest row. The `im` crate is
archived ([bodil/im-rs](https://github.com/bodil/im-rs)), so `imbl` 7.0.2
is its maintained fork.

Incremental evaluation mostly matters for search, not for playing a game.
At about 0.3 ms a branch, 10,000 branches take 3 s. A search engine will
want that cheaper, and the next lever is a cheaper fixpoint, not a smarter
cache (see the open questions).

## The plan

1. **A separate product.** It is a rules engine, not Insight (a spike) and
   not Gauntlet. It is **Chancellor of the Spires**
   (`crates/chancellor-of-the-spires/`); NAMES_FOR_FUTURE.md says why. Norn's
   Decree and Solve the Equation were the other candidates, and both rested
   on the word alone.
2. **Rust. The game is a typed state machine:** priority, the stack,
   choices, hidden information, randomness. Datalog can't be the whole
   engine, because Magic is Turing complete. Any Turing machine can be
   encoded as a game where every move is forced, so even predicting the
   winner is undecidable
   ([Churchill, Biderman and Herrick, 2019](https://arxiv.org/abs/1904.09828)).
   No fixpoint language without unbounded state can express that.
3. **Ascent for what is true now:** characteristics through the layers
   (CR 613), dependency (CR 613.8), and legality. This is approach (b): fixed
   general rules over Insight's nodes as facts.
4. **Insight's trees are lowered into Chancellor's own effects,** one per
   layer, with no serialisation and no second language. This revises the
   plan's first draft, which had the AST going in directly: see
   [ADR-0037](../adr/0037-chancellor-lowers-insights-trees-into-its-own-effects-and-applies-them-layer-by-layer.md).
5. **The first slice is the 571 pinned Modern-metagame cards**
   (`crates/vivisurgeons-insight/golden/modern-meta.txt`). The point is to
   feed back on the AST's shape before months of grammar work fix it in
   place.
6. **Tests are rules questions with one right answer,** like HANDS.md and
   Arena's scripted games.
7. **A whole-corpus diff on every change,** like Insight's `snapshot/` and
   Arena's "weird reaches" tooling: record each test position's derived
   characteristics, and fail on any that moved without being approved.
8. **Two modes over the same pure rules:**
   - **Playing a game and the UI:** recompute from scratch, gated by a
     version counter on characteristic-changing facts.
   - **Search:** persistent `imbl` states, forked per branch, each recomputed
     from scratch or reusing the parent's result when the gate allows.

   Salsa is not needed for either.

   Built (2026-11-05) with Typst's `comemo` instead of a version counter:
   `layers::characteristics` is memoized on the hash of the whole layer
   `State`, so no mutation can forget to bump a version, and each card's
   text is read by Insight once per process (`game::known`). Measured on
   the full replay of 1,061 games, output byte-identical: 129 s of CPU
   before, 99 s with the read cached, 82–87 s with both. Hashing the state
   costs less than the layer runs it skips. A fork in search shares the
   cache, since the key is the state's contents.
9. **A pinned Comprehensive Rules version to build against** (built: `crates/chancellor-of-the-spires/cr/`, and the flake check `cr-citations`). The repo is
   public and the CR is Wizards' text, so the pin follows
   `crates/gitaxian-probe/assets/pin.json`: commit the URL, the effective
   date and the sha256, fetch the text into `~/.cache` by hash, and never
   commit the text. The current version is
   <https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt>,
   effective September 25, 2026, sha256
   `8d860e451f20f38865b725b42d82feb714c725373dd8f3b32b8652b3eeb070ca`, with
   3,166 numbered rules ([rules page](https://magic.wizards.com/en/rules)).
   Insight already cites 177 distinct rule numbers in its source, README and
   semantics log. The pin has two uses:
   - a test that every "CR nnn.n" citation resolves in the pinned version;
   - when Wizards publishes a new CR, a rule-by-rule diff against the pin,
     intersected with the cited rules. That short list goes to an agent as
     a worklist of the nodes and semantics calls to recheck, and then the
     pin is bumped.

   It is the same principle as the snapshot: pin what you build against,
   and diff when it moves.

## The unique-CR stress set

Scryfall's Oracle tag `unique-cr-reference` marks the cards that have "an
entire rule in the CR just to cover this card and no other card". They are
the cards most likely to break an engine built from general rules, so they
were run against Chancellor's architecture on 2026-12-20, against the CR
pinned in `crates/chancellor-of-the-spires/cr/pin.json` (2026-11-06). The
tag holds 74 cards. Seven aren't legal in Vintage, so they are outside
Insight's corpus (Shahrazad, Power Play, Summoner's Bond, Wicker Picker,
Monitor Monitor, Plots That Span Centuries and Undercity), five
are Unfinity cards that are legal in Vintage but are Un-cards all the same,
and two (Kira Nerys, Firebrand; The Best of Both Worlds) are newer than the
committed snapshot and wait for the next Scryfall resync. That leaves 60.

Each card got one of three verdicts. **Runs** means Chancellor plays it
now, with a scenario test. **Representable as-is** means the state machine
and data model can hold the rule without restructuring: the work is a new
node lowered, a new decision or a new field. **Needs restructuring** means
part of the model has to change shape first. Until a card runs, the engine
refuses it by name: an Insight node with no lowering, "keyword champion",
"the game can't run its static ability … yet". Nothing is dropped.

### Needs restructuring, ranked by risk

1. **Volrath's Shapeshifter, CR 612.6 (layer 3).** "Has the full text of
   that card" is a text-changing effect, layer 3 (CR 613.1c), which the
   layers don't model at all (`model::Layer` starts at control). What a
   permanent runs is read from its card (`known(perm.card)`, at every
   ability lookup), and only a layer-1 copy (`become_copy`) can swap it. A
   copy is the wrong tool: a Clone copying the Shapeshifter has to copy its
   printed text (the card's ruling), and its text must follow whatever card
   is on top of the graveyard, continuously. The engine needs a per-object
   text source settled after layer 1 and before layer 4, and every ability
   lookup routed through it. **Large, and the riskiest**: it touches every
   place an ability is read.
2. **Grist, the Hunger Tide: a characteristic-changing static off the
   battlefield (CR 113.6b).** "As long as Grist isn't on the
   battlefield, it's a 1/1 Insect creature" changes Grist's types in the
   hand, the library, the graveyard and on the stack. The layers run over
   the battlefield's objects only (`layers::characteristics`), and a card
   anywhere else is read as printed. So "creature cards in your graveyard"
   miscounts Grist (its −5's ruling counts it), and a creature tutor can't
   find it. The engine needs the layers, or at least each card's own
   self-referential statics, applied to cards in every zone. **Medium to
   large**: every filter over a non-battlefield zone has to read derived
   characteristics, not printed ones.
3. **Obeka, Splitter of Seconds: extra steps (CR 500.10). Restructured.**
   "You get that many additional upkeep steps after this phase." The
   turn was a fixed sequence from untap to cleanup; it is now
   `game::plan::Turns`, the phases still to come with their steps, the
   extra turns waiting and the skips owed, which effects add to. A step
   after a phase comes in a phase of its own with its other steps
   skipped, as the rule's example has it, and is tested on the plan.
   Obeka itself waits on Insight, which breaks at "upkeep"; the
   extra-turn, extra-combat and skip cards that Insight reads run on the
   same structure (the crate's README, *Covered*).
4. **Spy Kit: an object with many names (CR 612.7).** "Has all names of
   nonlegendary creature cards" gives an object a set of names, and a
   characteristic name is one string now. The legend rule (CR 704.5j),
   naming a card, "the same name" and "a different name" (Tibalt's Trickery,
   CR 201.2c) all compare names. **Medium**, and wide.

### The cards

| Card | Rule | Insight | What Chancellor needs | Verdict |
|---|---|---|---|---|
| Doubling Cube | CR 106.6 and its example | reads (`AddMana(EachTypeUnspent)`) | a mana ability whose mana is the pool and the held mana less what its cost spent, added to the unrestricted pool | **runs** (`Adds::EachTypeUnspent`; the restriction and the `SpendUses` rider stay with the held mana) |
| Trinisphere | CR 601.2f, the rulings | reads (`CostFloor`) | a floor applied after the total cost, while untapped | **runs** (`lower::CostFloor`; a {2/C} cost under a floor is refused by name) |
| Mistbind Clique | CR 702.72c | reads (champion's parameter, `Event::Championed`) | champion as its two linked triggers (sacrifice unless you exile, return as it leaves), the exile linked to the permanent as Brain Maggot's is, and the championed event fired by it | representable as-is; refused as "keyword champion" |
| Fleshwrither | CR 702.71 | reads | transfigure as an activated ability: sacrifice, then a search whose filter compares mana value with the sacrificed permanent as it last existed; the search filter reads only types now | representable as-is; refused as "keyword transfigure" |
| Volrath's Shapeshifter | CR 612.6 | reads (`HasFullTextOf`) | layer 3 | **needs restructuring** (above) |
| Golgothian Sylex | CR 206.3b | reads (`NameOriginallyPrintedIn`) | a name filter against the set's list; the list is the CR's, so it would be built from the card index's earliest printings and checked against the pinned CR | representable as-is; refused (no lowering) |
| Apocalypse Chime | CR 206.3c | reads | as Golgothian Sylex | representable as-is |
| City in a Bottle | CR 206.3a | breaks: a state trigger, and a qualifier shared by "cast spells or play lands" | as Golgothian Sylex, plus a state trigger (CR 603.8) | representable as-is |
| Worms of the Earth | CR 608.3e's example, 614.17d | reads (`CantPlayLands`) | the play-land action withheld; "lands can't enter" applied to every zone and to a permanent spell resolving as a land (CR 608.3e: to the graveyard), read from how it would enter (CR 614.17d), which `EnterAsCopy` already decides first; the upkeep's choice to each player in turn | representable as-is |
| Yuriko, the Tiger's Shadow | CR 702.49d | reads | commander ninjutsu from the hand or the command zone, returning an unblocked attacker; entering attacking exists (CR 508.4, `game::enter`) | representable as-is; refused by keyword |
| Serum Powder | CR 103.5b | reads (`OpeningHandAction::AnyTimeCouldMulligan`) | a second answer to the mulligan decision: exile the hand, draw that many, declare again | **runs** (`Answer::Powder`; a hand with a card no one named is refused by name) |
| Thrasta, Tempest's Roar | CR 702.19c | reads (the keyword of its own, `Post::WasCastThisTurn`) | damage assignment past a planeswalker's loyalty to its controller in `Assign`; spells cast this turn are counted for storm already | representable as-is |
| Grist, the Hunger Tide | CR 113.6b (no rule names it) | reads (`IsA` while not on the battlefield) | characteristics off the battlefield | **needs restructuring** (above) |
| Flesh // Blood | CR 702.102 (fuse), 709.4d | reads | fuse: both halves cast as one spell, left then right | representable as-is |
| Karn Liberated | CR 104.6, 728 | reads (since 094110ff) | a new `Game` set up from the old one's cards, the exempt ones in exile, its instructions before the first untap step; a game is a value, so this is a constructor, not a change of shape | representable as-is; carried dormant |
| Aven Mindcensor | CR 701.23f | reads (since 094110ff) | a search of the top N cards: the `Search` decision over a prefix of the library | representable as-is; refused by name |
| Tibalt's Trickery | CR 201.2c | reads (since 094110ff) | a number chosen at random from the seeded RNG, "a different name than" | representable as-is; refused by name |
| Obeka, Splitter of Seconds | CR 500.10 | breaks ("additional upkeep steps") | extra steps, which `game::plan` now holds | representable as-is (restructured, above); refused at Insight's break |
| Spy Kit | CR 612.7 | breaks | a set of names | **needs restructuring** (above) |
| Drain Power | CR 106.13 | breaks | another player activating mana abilities as a spell resolves, then that pool moved | representable as-is (a decision during resolution) |
| Soulfire Eruption | CR 608.2f's example | reads | any number of targets, each with its own exile and damage | representable as-is |
| Altar of the Pantheon | CR 700.5a's example | breaks | devotion, which isn't modelled | representable as-is |
| Ashiok, Wicked Manipulator | CR 614.13b's example | breaks | a replacement on paying life as a cost; life is paid in one function | representable as-is |
| Stick Together | CR 700.8d | breaks | a party chosen per player | representable as-is |
| Steamflogger Boss | CR 701.45a | breaks | assemble needs Contraptions, which no Vintage-legal deck has, so the replacement never applies | representable as-is (dormant) |
| Garth One-Eye | CR 707.13 | breaks | a copy of a card made by name; copies of cards exist (`create_copy_of_card`) | representable as-is |
| Cryptic Spires | CR 207.5 | breaks | a choice made in deckbuilding, carried on the deck's card | representable as-is (deck data) |
| Circling Vultures | CR 116.2e | breaks | a special action at instant speed | representable as-is |
| Benevolent Blessing | CR 702.16p | breaks | protection whose state-based action spares the Auras and Equipment its controller controls already attached | representable as-is |
| Sideswipe | CR 115.7c | breaks | changing any targets of a spell on the stack | representable as-is |
| Reset | CR 503.2 | breaks | "after their upkeep step"; with more than one upkeep, after the first, which needs the step queue above | representable now, complete with the queue |
| Rasputin Dreamweaver | CR 122.4, 704.5r | breaks | a counter cap, and whether it began the turn untapped | representable as-is |
| Mjölnir, Hammer of Thor | CR 700.16 | breaks | worthy as a filter on equip | representable as-is |
| Breaker of Creation | CR 702.11g | breaks | hexproof from each color | representable as-is |
| Firkraag, Cunning Instigator | CR 506.7 | breaks | whether a creature had to attack this combat | representable as-is |
| Aegis of the Legion | CR 702.134c | breaks | mentor and its trigger | representable as-is |
| Avatar Aang | CR 701.65 | breaks | the bending actions; a reduction by colored mana that reduces generic too | representable as-is |
| Arcanum Wings | CR 702.65 | reads | aura swap, exchanging a permanent with a card in hand | representable as-is |
| Lymph Sliver | CR 702.64 | reads | absorb, a prevention | representable as-is |
| Frenzy Sliver | CR 702.68 | reads | frenzy, an unblocked-attacker trigger | representable as-is |
| Arcbound Wanderer | CR 702.43 | reads | modular counted by sunburst, the colors of mana spent, which the payment already records | representable as-is |
| Averna, the Chaos Bloom | CR 702.85b | breaks | cascade, then an action among the exiled cards | representable as-is |
| Henzie "Toolbox" Torre | CR 702.152 | breaks | blitz granted to spells, its cost reduced | representable as-is |
| Vizier of Many Faces | CR 702.128b | breaks | a copy exception that holds only if embalmed | representable as-is |
| Gift of Doom | CR 303.4k | breaks | an Aura turned face up and attached | representable as-is |
| Rage Extractor | CR 107.4g | breaks | a trigger on a spell with a Phyrexian symbol (`Shard::Phyrexian`) | representable as-is |
| Strong, the Brutish Thespian | CR 729.1a | breaks | rad counters' life loss replaced by a gain | representable as-is |
| Tifa's Limit Break | CR 701.11 | breaks | tripling, as doubling is | representable as-is |
| Kaya the Inexorable, Jared Carthalion, Fealty to the Realm, Edgar, Luxior, Elemental Resonance, Enhanced Surveillance, Hakbal, Zack Fair, Storm King's Thunder, Minthara, Tahngarth | no rule naming them was found by searching the pinned CR's text | Hakbal and Storm King's Thunder read; the rest break | emblems (Kaya), the monarch (Jared, Fealty), coin flips forced (Edgar), a planeswalker that isn't one (Luxior), mana by a mana cost (Elemental Resonance), surveil's count (Enhanced Surveillance), explore (Hakbal), counters and attachments moved (Zack Fair), copies of a spell (Storm King's Thunder), ward by an amount (Minthara), a creature put into combat by a control change (Tahngarth) | representable as-is: each is a new designation, object kind or decision, not a change of shape |

**Should the coverage exclusion end?** Not yet. Of the 60, 23 read whole
(11 of them since this run began) and 37 still break. The exclusion is
sound while that many break: each is a special case, and chasing the last
37 would move the headline for no general rule. Once most of them read, the exclusion could end and
the headline would hold Insight to them like any other card. Each card
that reads is in the snapshot either way, so its tree can't move unseen.

## Open questions

- **The cost of a fixpoint per branch.** Ascent's 0.3–0.5 ms at game scale
  is mostly per-run overhead. The plain Rust floor is about 100 times
  faster. Search may want an ascent program that keeps its relations
  between runs (re-running with monotone additions), or `ascent_run!`, or
  hand-written datafrog for the hottest strata. None of this was measured.
- **Retraction.** Compiled ascent only adds facts. A permanent leaving play
  is a retraction, so the plan recomputes. ascent-interpreter and
  differential-dataflow retract. DD's wasm run was not finished.
- **Choices and replacement effects inside the fixpoint.** CR 616 lets the
  affected player choose the order of replacement effects, and a choice is
  the state machine's job, not Datalog's. Where the fixpoint stops and a
  choice resumes is undesigned.
- **Rules at run time.** Approach (b) assumes every node kind gets a general
  rule at compile time. If some cards need rules of their own, as Arena's
  20% do, that is either a new general rule, which is a rebuild, or a
  runtime engine beside ascent. ascent-interpreter runs the same language,
  about 10 times slower, and runs in wasm.
- **Not measured:** the egglog and Scryer wasm failures (why they failed),
  differential-dataflow in wasm, Nemo, CLIPS compiled with emscripten (a
  different target from `wasm32-unknown-unknown`), and the Rete crates.

## Recommendation

**Ascent**, compiled, with abilities as data: Insight's nodes as facts under
one fixed set of general rules. It is the only option that builds and runs
in `wasm32-unknown-unknown`, writes the whole layers toy as rules (counts,
negation and the CR 613.8 order included), and keeps the AST's Rust types,
at 34 kB gzipped and 1.4 ms for 1,000 objects in Node. Recompute from
scratch behind a version gate for play, and fork persistent `imbl` states
for search. Salsa saved nothing a gate didn't, and it lost search by about
2.5 times because it can't fork. Keep ascent-interpreter as the fallback if
some cards really need runtime rules, since it is the same language and also
runs in wasm.
