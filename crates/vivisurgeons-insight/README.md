# Vivisurgeon's Insight

A spike. It asks one question: **how much of Magic can a grammar read from
Oracle text into a typed ability tree with no hole in it?** It is not a rules
engine. Nothing here runs an ability. It only reads one.

The card is *Draw three cards. Proliferate.* A parser cuts card text open to
see what is inside, and the namesake is the first test: it reads as
`[Draw { who: You, n: 3 }, Action { name: "proliferate" }]`.

## Run it

```
cargo run --release -p vivisurgeons-insight -- coverage --deck decks/lantern.deck.toml --deck decks/loam.deck.toml
cargo run --release -p vivisurgeons-insight -- card Swords to Plowshares
cargo run -- 2xm/321                     # from this directory: a printing (asks Scryfall for its name) or a name
cargo run --release -p vivisurgeons-insight -- sample 25
cargo run --release -p vivisurgeons-insight -- failing 2000            # or a milestone: failing modern-meta
cargo run --release -p vivisurgeons-insight -- snapshot               # rewrite snapshot/ after a scryfall sync; with a path, the driver's flat file
cargo run --release -p vivisurgeons-insight -- roundtrip               # or: roundtrip 2000, roundtrip --golden
cargo run --release -p vivisurgeons-insight -- lint                    # or: lint unbound-x --examples 20, lint --counts
```

It reads `~/.cache/scryfall/oracle-cards.jsonl` and `oracle-tags.jsonl`, the
files `scryfall sync` keeps. `--bulk` and `--tags` point elsewhere. The whole
corpus takes about 6 s on one thread.

## What counts as parsed

A card counts as parsed only if every ability on every face parses and the
parse consumes every token. No rule swallows "the rest of the sentence". Each
word is read by a rule that gives it a typed meaning, or the line fails.
Reminder text is dropped before parsing. Keyword names, card types, subtypes
and keyword actions come from Scryfall's catalogs in `vocab/`, not from a list
written by hand, with what the catalogs miss of the Comprehensive Rules'
own lists added: the subtypes of CR 205.3, the keyword abilities of CR 702
and the keyword actions of CR 701.

The corpus is paper Magic: every card legal or restricted in Vintage.
Vintage takes every paper set and bans only on principle, never for power,
so that one check leaves out the digital-only cards (Alchemy's
"perpetually"), the Un-cards, and the cards no paper game plays: ante,
dexterity (Chaos Orb), subgames (Shahrazad), Conspiracy's conspiracies and
the cards banned in 2020 for racist content. Before round 9 the corpus was
every card outside a "funny" set, 33,427 of them, and rounds 1–8 below are
measured against that. That test read the one printing the oracle bulk file
keeps for each card, so it also dropped 47 Vintage-legal cards whose kept
printing is Unfinity's, Saw in Half among them, though Saw in Half has
since been printed in other sets. Legality belongs to the card, not a
printing, so the Vintage test has no such hole.

Cards tagged `otag:unique-cr-reference` are left out of every figure. Each
has a rule in the Comprehensive Rules written for it alone, so any engine
handles it as its own special case. The tag holds 70 cards, and 64 of them
are in the corpus.

Cards that act on the draft are left out too: the 27 Vintage-legal cards of
the two Conspiracy sets that say "Draft this card face up", "as you draft" or
"you drafted" (`corpus::acts_on_the_draft`). The draft is over before the
game starts, so no tree could say what those lines do in play. The whole card
goes, not the line, or a card with a line missing would count as parsed.
Leaving them out took the corpus from 32,437 cards to 32,410, with 28,930
parsed before and after, and from 55,403/59,133 abilities to 55,395/59,068.
No milestone holds one.

## The numbers

| Round | What it added | Cards | Abilities | EDHREC top 1000 | Lantern | Loam |
|---|---|---|---|---|---|---|
| 1 | Lexer, objects, costs, the core effects, triggers, statics | 37.2% | 56.7% | 45.1% | 44.0% | 54.4% |
| 2 | Clause prefixes and suffixes (`may`, `unless`, `for each`, `where X is`, `if you don't`, delayed steps), `as ~ enters`, `becomes`, prevention, replacement effects | 43.7% | 62.3% | 57.8% | 58.0% | 68.9% |
| 3 | Conditional statics, `would … instead`, werewolf conditions, Class levels | 45.5% | 64.0% | 58.8% | 58.0% | 70.0% |
| 4 | Fixes for greedy rules (a zone eaten by the object before it), `X or another Y` | 46.3% | 64.6% | 60.3% | 58.0% | 75.6% |
| 5 | Aimed at EDHREC top 250: reflexive and intervening-if triggers, typed mana constraints, replacement events | 52.4% | 69.0% | 77.7% | 72.0% | 87.8% |
| 6 | Top 500: copy exceptions, `for each` clauses, top or bottom of a library, a subject with a list of predicates | 56.8% | 72.2% | 88.7% | 81.0% | 90.0% |
| 7 | Top 1000: damage doublers, digging until a card, repeated processes, extra phases, aura-made creatures | 60.7% | 74.9% | **100%** | 86.0% | 92.2% |
| 8 | The Modern metagame: suspend, energy, reflexive triggers that keep their target, one-shot shields, delayed triggers for a turn, domain and converge, tiered modes | 67.5% | 79.5% | **100%** | 89.0% | 95.6% |
| 9 | Card by card through my decks, Standard, the top 2000 and the precons, one sentence per commit; the corpus becomes Vintage-legal cards | 76.7% | 85.9% | 99.9% | 95.0% | 98.9% |

There are 31,964 cards and 58,272 abilities. After round 9 the grammar is
about 11,900 lines in `src/parse/` over a 3,300-line AST, and the corpus runs
in about 6 s. The top 1000 is short one card, Saw in Half (rank 582), which
the old corpus had dropped.

Rounds 1–4 were written by hand against the whole corpus. Rounds 5–8 were
written by agents working through `insight failing N` (the failing abilities
among the EDHREC top N, in rank order) or `insight failing modern-meta`.
Each round was checked against a snapshot of every tree from before it. No
tree was lost, and every tree that changed was read and judged a correction.
Since round 9 that snapshot is committed (*The snapshot*, below), so the
check is no longer a step someone has to remember.

## Milestones

Each milestone is a set of cards that must all parse. `insight coverage`
reports every one. The lists in `milestones/` say where they came from, and
`insight failing <name>` is the worklist for one.

| Milestone | Cards | Abilities | Status |
|---|---|---|---|
| EDHREC top 1000 | 990/991 (99.9%) | 1801/1802 (99.9%) | pinned; Saw in Half was outside the old corpus |
| My decks: every card in the 20 decks of cramt/mtg | 1201/1207 (99.5%) | 2498/2504 (99.8%) | reopened by 3 new decks; 1023 cards pinned |
| Standard after the early-2027 rotation: every card Scryfall makes legal in `future` | 3645/3812 (95.6%) | 7432/7603 (97.8%) | TRK added; 7 previewed NAU cards stay outside the corpus until it releases on 2027-02-05 |
| Modern metagame: every card in MTGGoldfish's 60 archetypes, sideboards included | 571/571 | 1164/1164 | done |
| MTGO logs: every card that keeps a cached Magic Online game from Chancellor's replay | 238/554 (43.0%) | 906/1235 (73.4%) | round 1's 149 done; round 2 (2026-12-20) adds the 414 still blocking a game |
| All of Standard | 5059/5452 (92.8%) | 10560/10969 (96.3%) | |
| EDHREC top 2000 | 1907/1987 (96.0%) | 3760/3848 (97.7%) | |
| EDHREC top 5000 | 4549/4977 (91.4%) | 9623/10079 (95.5%) | |
| Commander precons | 5308/6151 (86.3%) | 11337/12228 (92.7%) | |

Cards tagged `unique-cr-reference` are left out of the lists too, so Karn
Liberated and Trinisphere show up as not matched.

A finished milestone is pinned: `insight pin 1000` writes every face's text
and trees to `golden/edhrec-1000.txt` (and `insight pin modern-meta` to
`golden/modern-meta.txt`), and `tests/golden.rs` reads each one
again and fails if a tree moved. Read each moved tree in the failure, then
bless the change with `UPDATE_GOLDEN=1 cargo test -p vivisurgeons-insight
--test golden` and commit the file with it, so the diff shows what changed.
The test needs no bulk file, so CI holds the grammar to it.

## The snapshot

A golden file covers its milestone. The rest of the corpus is held by
`snapshot/`: every face of every card, in the golden format, with the trees
it reads into now and the lines that break as `BROKE at …`. The same test
reads it, so a change that re-reads a card nobody was looking at fails
until its moved trees are read and blessed, a card that stops parsing is a
failure, and one that starts parsing is a diff in the commit that taught
it. The failure prints only the part of each tree that changed.

It is 22 MB in 256 files, split by a hash of the card name, so a commit
that moves a few trees rewrites a few files of about 90 KB, not one the size
of the corpus. `insight snapshot` writes it again from the bulk file; run it
after `scryfall sync` brings new cards or new Oracle text, and commit that
on its own, so the grammar's diffs are not mixed with Scryfall's.

## The round trip

A tree is meant to hold everything the text says that matters to the game:
every subject, zone, quantity, duration, condition and back-reference. A tree
that lost such a word cannot say it again, so `src/unparse.rs` renders every
tree back into Oracle text and compares it with the line it came from. It
renders from the typed nodes alone; nothing in a tree holds source text.

The comparison reads both sides with the lexer, so reminder text, case,
whitespace and the card's name as `~` are already the same, and "a" equals
"an". Everything else it forgives is built in one module, `syn` (`src/unparse/syn.rs`), and each
entry says why its forms mean the same. Most are English: agreement and
punctuation (a number in digits or words, "it" or "them", how the clauses of
one ability are joined, CR 113.2c and 608.2c), ellipsis and word order (a
subject or verb said once for two clauses, "if" before or after its clause),
back-references ("it", "that card", "the token"), and words the rules read
the same with or without ("each of", "also", "whichever comes first"). The
rest the Comprehensive Rules make identical: "this creature", "this Aura",
"this spell" or "~" as "this card" (CR 700.7), "when"/"whenever" (CR 603.1),
"enters"/"enters the battlefield" (CR glossary), "first"/"precombat main
phase" (CR 505.1a), whose library a card goes to and "its graveyard" as its
owner's (CR 400.3), "put"/"return" (CR 400.6), "remains on the
battlefield" (CR 400.7), "remains tapped" in a "for as long as" (CR 611.2b), "protection from each color" (CR 105.1),
"protection from A and from B" (CR 702.16g), "has base power and
toughness"/"becomes" (CR 613.4b), "It's still a land" as its own sentence
(CR 205.1b), and "When X and whenever Y" (CR 603.1b).

The line between the tree and that list is the game: a difference that
changes what happens (timing, who acts, which zone, past or present, some
or all, may or must) is a node; a difference only in wording is a synonym.
The semantics log, `semantics/`, records each call, one row per file.

| Set | Round-trip |
|---|---|
| EDHREC top 1000 (pinned) | 1800/1800 (100%) |
| Modern metagame (pinned) | 1164/1164 (100%) |
| My decks (pinned) | 2136/2136 (100%) |
| EDHREC top 2000 | 3758/3758 (100%) |
| All parsed abilities | 55384/55403 (99.97%) |

`tests/roundtrip.rs` holds every pinned ability to it. A second test renames
each pinned card, in its name and in its text (the whole name, and a leading
part of a legendary's name, CR 201.5c), and fails if any tree moves.

Making the top 1000 round-trip found 18 kinds of tree that parsed completely
and meant something else, and 60 of the 1800 pinned trees moved when they
were fixed:

- **Misread.** "Otherwise" read as "If you don't" (it is the other branch of
  an "if", not an option declined). "It's an enchantment" read as "becomes"
  (a returned permanent is that as it enters, CR 611.2e). "If it was a
  creature" and "if it had counters on it" read in the present. "That many
  plus one counters are put on it" read as "you put". "Any of that mana is
  spent on" read as all of it. "Cards revealed this way" read as "from among
  them". Cloud Key's "choose artifact, creature, …" read as choosing objects.
- **Dropped.** "The next end step" and "the next turn's upkeep" read as "the
  end step". "Any number of target creatures" read as "up to X". "Doesn't
  untap during your untap step" and "… its controller's" read alike.
  "Equip legendary creature {3}" dropped "legendary creature". "Combat damage
  to a player or planeswalker" dropped the planeswalker. "The next spell you
  cast this turn" read as one already cast. "That damage" read as "the
  damage dealt this way". "A second target" read as "another target", which
  CR 115.3 does not make the same.
- **Referents.** "That color" and "the chosen color" are told apart, since
  inside "for each color" the first is each pass's color; "the other" is what
  the earlier choice left, not "it"; "this creature or another" keeps
  "this creature".

Beyond the top 1000 it found more: "Each player shuffles …, then draws
seven cards" read as *you* draw, "choose a nonland card name" dropped
"nonland", and "second main phase" read as "postcombat" (CR 505.1b counts
main phases). Making the Modern metagame parse found more trees the grammar
already read wrongly: "cards you don't own" read as "cards your opponents
own" (in Two-Headed Giant a teammate owns cards too), "choose target
opponent" as "choose an opponent" (which does not target), a Saga's "II —"
as an ability word, a sorcery's "The next Dragon spell you cast costs …" as
a static, and a bare "its graveyard" as its controller's (CR 400.3 makes it
the owner's). The 23 corpus abilities that still do not round-trip are
listed by `insight roundtrip`. Twelve of them say a zone "in" or "from" where
Oracle is not consistent with itself ("reveal any number of artifact cards in
your hand", Metalworker; "… from your hand", Arsenal Thresher): the renderer
picks the preposition from what the sentence does with the object, and the
round trip no longer takes either word.

After round 4 the parser read an evenly spaced sample of 25 successful parses.
24 were right. The 25th dropped the subject of "it explores". That led to a
fix across the AST: every subject, zone and source the grammar reads is now
kept in the tree. Before the fix, a discarded word still counted as a success.
The numbers did not move, which is what a change that only keeps information
should do.

## References are binders

"Destroy target creature. Its controller gains 2 life": the tree binds
the target once and names it twice. Every object a reference points back
at is a binder: `Ability::Let` for what is fixed as the ability is put on
the stack or triggers (targets, the trigger's object, what a cost names),
`Effect::With` for what comes to exist as it resolves (a card searched
for, a token), and a `ForEach`'s object. A reference is `Bound(i)`, the
binder `i` places out among those in scope; `Introduced(i)` marks where
the text says the object in full. Golden files print each binder's name
beside it (`Bound(0) /* target */`). The semantics rows [backref] and
[binders] give the rules; `tests/backref.rs` checks every reference
in the corpus names a binder in scope its words fit. Of 8638 references,
68.8% have one object they can mean and 30.4% several, where the nearest
that fits is taken, as a bare "it" always was; 58 have none.

## The lint

The round trip catches a tree that lost a word. It does not catch a tree
whose words all come back under the wrong node: "it" pointing at nothing, a
creature compared with itself. Many of those a machine can see, and
`insight lint` (`src/lint.rs`) looks for them in every parsed tree, walking
each in text order (`src/walk.rs`):

| Kind | What it finds | Corpus |
|---|---|---|
| unresolved-reference | "it", "that creature" that no object said before it fits, so the tree points it at nothing (`Quant::Unresolved`). Every other reference names the binder of the object it means ([binders]): a target, a card drawn, milled or looked at, an earlier paragraph's object (CR 608.2c), a linked ability's (CR 607.2a). "Those players" and "those counters" are no objects and are not counted | 9 |
| dangling-that-player | "that player" with no player before it. A player named by the trigger ("deals combat damage to a player", "each player's upkeep", but not "each upkeep" ([each-step-names-no-player])) or by an owner's zone counts, and the player of the same effect does ([that-player-in-effect]) | 2 |
| self-comparison | both sides of a comparison the same expression, or a filter that relates the object it tests to itself, which every object passes: "cards with the same name as the exiled card" read `SameNameAs(Itself)` (Pick the Brain, until b45 let a later paragraph see what the earlier one exiled), "a card that shares a card type with the cycled card" read `SharesType { with: Itself }` (Unpredictable Cyclone, until b63 bound the cycled card to its event). Inside an amount `Itself` is the object the amount is worked out for, so "for each other creature with the same name as that creature" is not one | 0 |
| spell-in-zone | a spell in a zone other than the stack (CR 112.1) | 0 |
| permanent-state-off-battlefield | a spell or card that is tapped, attacking, enchanted or equipped | 0 |
| state-of-triggering-spell | a permanent's state tested of the spell that triggered the ability | 0 |
| equipped-equipment | an equipped Equipment (CR 301.5) | 0 |
| bare-other | "other" with no kind of object | 0 |
| unbound-x | an X that no mana, additional, keyword or activation cost defines, no "where X is", and no cost the ability asks for ("you may pay {X}", CR 107.3a, 107.3f), or the X of the spell that triggered the ability (CR 107.3e) | 0 |
| fight-one-object | one object fighting itself | 0 |
| types-without-card-type | "is a black Dragon" read as a list of types with subtypes and no card type | 0 |
| sort-mismatch | a reference bound to an object its words can't name, or one effect whose two sides are the same binder (`src/lint/sorts.rs`) | 1 |
| branch-binder-outside | a `With` binding an object that only one mode or one `May`, `IfYouDo`, `IfYouDont` or `If` branch inside it says, so it is described before the choice that decides whether it exists ([branch-binds]). The decision is `binders::into_branch`'s own (`branch_moves`), asked of every `With`, so its exceptions hold: a target, a binder several modes say, a token made before the branch, what a "may" looked at. `into_branch` runs on every list, a loop's body and a branch's too, so none is left (b45: From the Ashes, Wave of Vitriol, Clarion Ultimatum, Krenko's Buzzcrusher had a pass's found card outside the pass's "may") | 0 |
| plural-bound-property | a property of one object (owner, controller, mana cost, mana value, power, toughness, base power, X) read off a binder that holds a set ([each-itself]): "return those cards to the battlefield under their owner's control", "the flashback cost is equal to its mana cost", "creatures can't attack you unless their controller pays" read one owner, cost or controller for the whole set where each object has its own (`Itself`). A `ForEach`'s binder is one object at a time, "the total power of those creatures" is `Total`, and "those players" (`Player::Those`) are several, so none of them is one. `binders::bind` rewrites each one it finds to `Itself` where an effect or a static acts on each object of the set in turn (`lint::plural::each_itself`, b45: 62 trees, the returns under "their owner's control", the attack and block taxes, the flashback and escape costs and the P/T equal to its mana value). The 1 left has no such object: Hum of the Radix's "each artifact its controller controls" is in a filter, where `Itself` is the object tested. Ravenous Gigantotherium's "where X is its power" was a wrong reference (b46, [x-not-what-it-counts]), and Seeds of Innocence (twice) and Trial of a Time Lord are loops now (b46, [owner-of-each]) | 1 |
| pass-binder-outside | a `With` or `Let` binder bound outside a loop (`ForEach`, `ForEachCardType`, `ForEachColor`) that its pass decides, so one object stands for every pass ([dig-per-pass]): its description says the pass ("that player" of a loop over players, "of that type", "of that color", or the set the loop goes over) and a reference to it is said in the pass, or it is no target and no [pass-pile] `Made` and the pass first says it. A target whose words say no pass ("for each opponent, target creature you control deals 1 damage to that player") is chosen once and passes (`src/lint/pass.rs`). Found by the b69 overseer: the per-opponent targets lifted to the `Let` (Mass Mutiny, Molten Primordial, Hideous Taskmaster, In the Darkness Bind Them, Hapatra, Luminate Primordial, Mega Flare, Tolarian Contempt, Tasha, Juvenile Mist Dragon, Reverend Mother Jessica), Atraxa, Grand Unifier and Portent of Calamity's card outside `ForEachCardType`, Reap Intellect's search outside the loop over the set (Doubling Chant and Dichotomancy, b70 fixed); Ultimate Magic: Meteor and Nihiloor failed it before 5ab8b303; the 11 per-opponent targets are bound in the pass since b72 ([pass-target]), and Atraxa's and Portent's card per card type ([pass-pile]) | 1 |
| instead-restates-partial | an `Instead` whose replacement begins with the verbs, in order, of two or more instructions just before it in its list, standing after them as a sibling, so it replaces only the last ([instead-restates]): "Target player draws four cards, then discards three cards. If you cast this spell during your main phase, instead that player draws four cards, then discards two cards" draws eight in the main phase. A verb is an effect's variant, never its arguments, which the replacement is there to change; a `With` counts by the verbs it wraps, so one the `Instead` follows that holds them all is the [instead-restates] `With` case and passes, and an `Instead` that says only the one instruction before it again ("… instead destroy all creatures, then create two 1/1 …") is the ordinary replacement (`src/lint/restates.rs`). A flat run [instead-restates] puts in a `Run` (Careful Consideration, Ceta Sanctuary, Tallyman of Nurgle since b75) passes too | 0 |
| per-pass-event | a trailing `ForEach`, or a `Repeat` ("for each time it was kicked", "for each 1 damage prevented this way"), whose one clause is a life gain, life loss, token creation, counter placement, damage, mill or discard ([for-each-is-the-amount]): "You gain 1 life for each creature you control" is one life gain of that many (Ajani's Pridemate's ruling), so a loop that makes one event per creature counted is the wrong tree. The parser folds the count into the verb's amount; what is left is a verb whose amount it can't scale (`src/lint/per_pass.rs`) | 0 |
| where-x-binder-outside | a `With` or `Let` binder whose own words say an X that a `Where` of its ability defines ("exile the top X cards", "up to X target creatures", "a creature card with mana value X or less"), bound outside every such `Where`, so the object is fixed where X has no value ([where-x-binds]). `unbound-x` reads the inlined tree, each binder back in place, so it never sees one hoisted (`src/lint/where_x.rs`, b85: Birthing Ritual and Rotisserie Elemental fixed; b86: Ravenous Gigantotherium and Aurelia's Vindicator, whose target count is fixed as the ability is put on the stack (CR 601.2c), take an X around the whole ability, `Ability::Where`) | 0 |

The zeros are kinds earlier rounds fixed (Wild-Magic Sorcerer's spell in
exile, Sage-Eye Avengers comparing its power with its own), and the lint
holds them there. `tests/lint.rs` holds the pinned trees to no violation of
any kind but its `PINNED_FAULTS` (trees pinned before a lint saw them, a
list that only shrinks), and the rest of the corpus to `tests/lint-baseline.txt`: a count
that rises fails the test, and a count that falls is lowered with
`UPDATE_LINT=1 cargo test -p vivisurgeons-insight --test lint`. A golden
file carries each face's mana cost (`cost:`) for the X check.

## What the curve says

**The gain per round falls fast: +6.5, +1.8, then +0.8 points of cards.**
Round 1 had the common templates. Each later round fixed structure, not single
cards, and still bought less.

**The tail is sentences, not templates.** After round 4, 21,463 abilities
fail, in 19,430 distinct shapes, even with digits made equal. 90% of failing
abilities are the only one of their shape. The most common failing shape
covers 38 abilities (*Start your engines!*, which is not in Scryfall's
keyword-ability catalog). By the 40th shape, a shape covers 7. A rule written
for one shape now buys a handful of cards.

**Card coverage is lower than ability coverage, and always will be.** A card
needs every one of its abilities, so one unusual line sinks it. After round 4
two thirds of abilities parsed but fewer than half of cards; after round 8,
four in five abilities and two in three cards.

**Aiming at a list breaks the plateau for that list.** Rounds 5–7 took the
EDHREC top 1000 from 60% to 100%, and the corpus still rose 14 points, because
a template written for a played card is shared with unplayed ones. After round
7, 15,186 abilities fail, in 13,842 distinct shapes: still 91% one of a kind.
The corpus tail did not get more regular; it got smaller. Round 8 did the
same for the Modern metagame, 67% to 100% of its cards, and the corpus rose
another 6.8 points. After it, 12,419 abilities fail, in 11,410 distinct
shapes.

**Played cards are more regular.** The EDHREC top 1000 sits 14 points above
the corpus, and Loam's list sits 29 points above. Lantern sits at 58%, because
it is built from odd cards: *Players play with the top card of their
libraries revealed*, Sensei's Divining Top, Mana Drain, Chaos Warp.

After round 4, the tokens failing lines broke at were general grammar: `,`
(1,445), `.` (842), `turn` (520), `or` (459). After round 7 they are still
`,` (1,341) and `.` (1,038), and after round 8 `,` (1,281) and `.` (819).
`insight coverage` prints the full list.

## Verdict

**Templates get about two thirds of Magic's abilities and plateau.** The
remaining third is mostly one-off sentences, so the work stops being "write
the grammar" and becomes "write each card". Round 9 is that work: about 210
commits, each teaching the grammar one card's sentence, took the old corpus
from 67.5% to 74.7% of cards (at b9a2922), about ten cards a commit. It has
not plateaued yet, but each commit buys fewer cards as the tail thins.

That rules out *parse Oracle text and you have an engine* for all of Magic.
For a **fixed card pool** it is doable, and round 7 showed it: the 1000 most
played Commander cards all read into typed trees, with no catch-all and no
per-card override. The last 112 included Opposition Agent, Torment of
Hailfire and Darksteel Mutation, and each took a general rule, not a special
case. Round 8 did the same for the 571 cards of the Modern metagame, from
Suspend to Teferi's sorcery timing. The milestones above are the next pools.
Lantern still has 5 failing cards and Loam 1, and the same approach would
finish both.

Two warnings for anyone who builds on this:

- **A parse is not semantics.** Until round 5, `IfYouDo` also held "When you
  do", which is a reflexive trigger in the rules (CR 603.12), not a condition.
  The tree says what the text says, and choosing its nodes is already a
  claim about the rules. An engine still has to give each node a meaning
  under the layers, the stack and replacement rules.
- **Greedy rules mislead silently.** Twice a list rule ate a word that
  belonged to the next clause (`any target and you gain 3 life`, `lands from
  your graveyard`). A grammar this size needs a sample read by eye after every
  round, as `insight sample` does. A coverage number alone does not catch a
  parse that is complete and wrong; the round trip catches the ones that
  lost or misread a word, but not a tree whose words all come back with the
  wrong node under them. `insight lint` catches the ones a machine can see.
