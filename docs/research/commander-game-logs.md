# Commander game records Chancellor could replay

Chancellor's oracle today is Magic Online logs of two-player 60-card games
(the chancellor README's *Real games*). Nothing in that corpus exercises
Commander's own rules: three or four players, turn order round a table, a
player leaving the game (CR 800.4, CR 800.4a), the command zone (CR 903.6),
commander tax (CR 903.8), commander damage (CR 903.10a), colour identity
(CR 903.4), or "each opponent" with more than one opponent. This note asks
where real multiplayer and Commander game records come from, what they
record, and which one to build on first. Measured 2026-12-20.

## The answer in one paragraph

The source the fetcher already uses has Commander games. They are few:
logs.pennydreadfulmagic.com lists **101 Commander-family matches**, 79 of
them with three or four players. The existing parser reads them already,
apart from four new kinds of line. They are ground truth: every line is a
play Magic Online's client judged legal. Build on them first. For volume,
use Forge's headless simulator, which plays seeded N-player Commander games
and logs life changes, damage, zone changes and targets, but treat it as
another engine's opinion and check any disagreement against the CR. XMage's
test suite has 578 hand-written multiplayer and Commander rule assertions
that can be ported into `scenarios/`. Nothing else turned up is a usable
corpus.

## 1. logs.pennydreadfulmagic.com, Commander formats (existing source)

**What it is.** PDBot is a bot that watches Magic Online games and uploads
the client's game log. The site's About page says PDBot "observes people
playing games on Magic Online, and provides the role of judge, informing
players with legality and bug information"
([about](https://logs.pennydreadfulmagic.com/about/)). The site's code is
`logsite/` in
[Penny-Dreadful-Tools](https://github.com/PennyDreadfulMTG/Penny-Dreadful-Tools)
(MIT). PDBot's own library is
[PennyDreadfulMTG/PDBot](https://github.com/PennyDreadfulMTG/PDBot) (C#;
the repository declares no licence). How PDBot comes to watch a given game
is not in either public repo: **not verified**.

**Which formats exist.** PDBot's format enum
([DetermineFormat.cs](https://github.com/PennyDreadfulMTG/PDBot/blob/HEAD/PDBot.Core/DetermineFormat.cs))
names `Commander`, `Commander1v1`, `PennyDreadfulCommander`,
`FreeformCommander`, `DuelCommander` and `MTGBrawl`. It maps a Commander or
Commander1v1 game whose comment says Penny Dreadful to
`PennyDreadfulCommander`. The listing route `/formats/<name>/` filters by
the format only if the database knows the name; otherwise it lists every
match
([matches.py](https://github.com/PennyDreadfulMTG/Penny-Dreadful-Tools/blob/HEAD/logsite/views/matches.py)).
So a listing that starts with the site's newest match is the fallback, not
a format. Measured that way on 2026-12-20:

| Listing | Matches | Players per match | Games | Dated |
|---|---|---|---|---|
| `Commander` | 49 | 46 with 4, 3 with 2 | 49 | 2024-05-16 to 2026-03-17 |
| `PennyDreadfulCommander` | 50 | 24 with 4, 9 with 3, 7 with 2, 10 with 1 | 55 total with Duel | 2024-05-13 to 2026-09-20 |
| `DuelCommander` | 2 | 2 | (in the row above) | |
| `Commander1v1`, `FreeformCommander`, `MTGBrawl` | fallback, none of their own | | | |

That is 101 matches and about 25,000 timestamped lines (14,037 in
`Commander`, 11,319 in the other two). The one-player matches have only
one player named, which the replay already sets aside as a setup stop.
Several of the `Commander` comments are casual-table rules ("no cEDH win
cons", "please don't scoop, it's kingmaking"), so these are casual pods,
not cEDH.

**What a Commander log records.** It is the same export as the two-player
logs (`/export/<id>/`, header of format, comment, modules and players),
with these additions, counted over all 101 matches:

- `P chooses [C] as their commander.` (281 lines) and `P chooses [C] and
  [C] as their commanders.` (18, partner pairs), before the mulligans. This
  names each player's commander, which also gives the deck's colour
  identity (CR 903.4).
- `P has been dealt N total damage by Q's commander, [C].` (218 lines). N is
  the running total, so it is a checkable number. When the engine tracks
  combat damage by commander (CR 903.10a), each line is an assertion.
- Turn order round the table: `Turn 1: A`, `Turn 1: B`, `Turn 1: C`,
  `Turn 1: D`, then `Turn 2: A`. Each player's turns are counted
  separately, as the replay already counts them.
- `P is being attacked by [C]` names the defending player (805 lines). In a
  four-player game that is the attack target, which two-player logs never
  needed.
- Leaving the game, CR 800.4: `P has conceded from the game.`, `P loses the
  game.`, `P has lost the game due to disconnection time out.` (5), `P is
  now a watcher.` (76), `P has voted to eject Q. N more votes are required
  for ejection.`, and a final `P wins the game.`

What it does **not** record: no line says a commander went to the command
zone or was cast from it. A recast is a plain `casts [C]`, and the tax
(CR 903.8) shows only in whether the mana works out. Life totals are not
printed, as in the two-player logs. The deck size is not printed either;
CR 903.5a says 100. Starting life is CR 903.7's 40 for multiplayer
Commander. Whether Magic Online's two-player Commander games start at a
different total is **not verified**, and the log can't say.

**What today's tools make of it.** The 49 `Commander` logs, put through
the built `chancellor-logs coverage` with an isolated `HOME` (the real
cache untouched):

- 3 of 49 games parse into events whole, and Insight reads every card in 9.
- 487 unrecognised lines fall into 77 kinds. The top four are the
  commander choice (151 + 17), commander damage (115) and "is now a
  watcher" (76).
- `replay` replays none of them, because none both parses whole and has
  every card read.

So the parser needs four new kinds of line. The replay needs more: N
players, 40 life, 100-card hidden libraries, commanders in the command
zone at the start (CR 903.6), and a player leaving (CR 800.4a).

**How it plugs in.** Same fetcher, same parser. `fetch --formats
Commander,PennyDreadfulCommander,DuelCommander` already works with the
listing URL it builds (`{SITE}/formats/{format}/?page=N`). The whole set
is about 110 requests, two minutes at the fetcher's one request a second.
`log::parse` gains the four kinds of line above as typed events.
`replay::replay` gains the setup.

**Risks.**

- **Volume.** 101 matches is enough for a milestone of its own, but not for
  coverage statistics. Games are long: a median of 266 lines, and a
  median of 72 distinct cards named per `Commander` game.
- **Terms.** The site's `robots.txt` has two `User-agent: *` groups: a
  Cloudflare-managed one with `Allow: /` and
  `Content-Signal: search=yes,ai-train=no,use=reference`, then the site's
  own group at the end, `Disallow: /`. Under RFC 9309 groups for the same
  agent merge, and an equal allow and disallow resolve to allow, so the
  file permits crawling by the letter. The operator's own line plainly
  means "don't". This already applies to the existing two-player fetch, not
  only to Commander. On 2026-12-20 the operator was asked and is fine with
  `chancellor-logs fetch` taking the logs, two-player and Commander alike.
  Keep the logs uncommitted, as now.

## 2. Forge's headless simulator (a generator, another engine's opinion)

**What it is.** [Card-Forge/forge](https://github.com/Card-Forge/forge),
GPL-3.0, Java 17, actively developed (last push 2026-12-20). nixpkgs has it
as `forge-mtg` (2.0.16), so it can be pinned declaratively.

**Simulation mode.** `forge sim -d deck1 … deckX -f Commander -n N -s SEED
[-c SECONDS] [-a AIPROFILE…]`
([SimulateMatch.java](https://github.com/Card-Forge/forge/blob/master/forge-gui-desktop/src/main/java/forge/view/SimulateMatch.java)).
Each `-d` deck becomes an AI player, so four decks make a four-player
game. `-f Commander` registers each player with `RegisteredPlayer.forCommander`,
and `DuelCommander` is handled too. `-s` seeds the RNG. The full game log
prints unless `-q` is given. Without `-q` it prints every entry type
(`getLogEntries(null)`).

**What the log records.** `GameLogEntryType`
([source](https://github.com/Card-Forge/forge/blob/master/forge-game/src/main/java/forge/game/GameLogEntryType.java))
covers turn, phase, mulligan, zone change, player control, damage, life,
land, discard, combat, add to stack, resolve stack, replacement effect,
mana and game outcome.
[GameLogFormatter.java](https://github.com/Card-Forge/forge/blob/master/forge-game/src/main/java/forge/game/GameLogFormatter.java)
shows that a stack entry carries its target description, a life entry
carries the old and new totals, and a damage entry carries amount, source,
target and whether it was combat damage. That is more than Magic Online
prints: life totals, resolutions and zone changes are all there. The
entries are localised human-readable strings, not a structured format.

**Volume and players.** Unlimited, any player count the engine supports,
on demand, reproducible by seed. And the decklists are known, so a replay
needs no hidden-card guessing. That removes the whole fetchland and
hypothesis machinery the MTGO replay carries.

**How it plugs in.** A new parser: a second `log` front end producing the
same typed events, plus the life, damage and zone-change events MTGO never
gives, which become assertions. The comparison works as a differential
test, not a replay of ground truth.

**Risks.**

- **Forge is not ground truth.** Its cards are scripted by hand, and it has
  527 open issues, 48 of them mentioning "commander" (GitHub search,
  2026-12-20). A disagreement is a question for the CR, never
  automatically Chancellor's bug.
- **AI play is narrow.** AI games explore the lines an AI picks, not the
  odd ones humans play.
- **Licence.** The GPL covers Forge's code. Running it as a separate
  program and reading what it prints doesn't bring its code into this repo
  (my reading, not legal advice). Don't vendor its card scripts.
- **Not run here.** I read the source but didn't run a simulation, so
  output shape, speed and Commander stability are **not verified**. The
  next step is one seeded four-player run.

## 3. XMage's test suite (rules scenarios, not logs)

**What it is.** [magefree/mage](https://github.com/magefree/mage), MIT,
active. Its `Mage.Tests` module scripts small games and asserts the
result, with base classes for multiplayer and Commander:
`CardTestCommander4Players` (`CommanderFreeForAll`, 20 life in the test
base, turn order A → D → C → B), `CardTestCommander3PlayersFFA`,
`CardTestCommanderDuelBase`, `CardTestMultiPlayerBase`,
`CardTestMultiPlayerBaseWithRangeAll` and
`CardTestOathbreaker3PlayersFFA`
([base/](https://github.com/magefree/mage/tree/master/Mage.Tests/src/test/java/org/mage/test/serverside/base)).

**Volume.** A sparse clone at master on 2026-12-20 has **166 test classes
extending those bases, with 578 `@Test` methods**, out of 9,438 in the
whole suite. They include the Commander rules Chancellor lacks: commander
cast and tax (`commander/duel/CastCommanderTest`,
`continuous/CommandersCastTest`), colour identity
(`commander/CommanderColorIdentityTest`), partners, a player leaving
(`commander/FFA3/PlayerLeftTest`, `continuous/PlayerLeavesGameTest`,
`multiplayer/ChoosePlayerLeftGameTest`), and range of influence. A typical
test is a few lines: `concede(1, PRECOMBAT_MAIN, playerA)`, then
`assertCommandZoneCount(playerA, "Ob Nixilis of the Black Oath", 0)`.

**How it plugs in.** As cases in
[`scenarios/`](../../crates/chancellor-of-the-spires/scenarios/), whose
`commander.md` already has the right shape (Cards / Board / Does / Then /
Because / Source). Each port needs its own CR citation, with the XMage file
as its **Source**. This is a worklist of hand-picked cases, not a corpus to
replay.

**Risks.** These are XMage developers' expectations. Most are written
against a judge ruling or a bug report, but some test XMage's quirks (for
instance the 20-life test base, not CR 903.7's 40). Port each one only
after reading the CR.

**Triaged at `33eab477` (2026-12-21).** 165 classes extend the five bases
(the 166 above counted a base class among them; five reach
`CardTestCommander4Players` through `CardTestCommander4PlayersWithAIHelps`),
with 578 tests. `CardTestMultiPlayerBaseWithRangeAll` puts every player in
range, as Chancellor plays, so only `RangeOfInfluence.ONE` tests are
skipped as range of influence. By what Chancellor does with each class's rule:

| Verdict | Classes | What |
|---|---|---|
| Holds, ported and running | 9 | commander cast and tax, partners, the command-zone return, 21 commander damage, a player leaving (their commander, permanents, the turn, a target, combat damage), turn order |
| Could: the rule runs, the card doesn't | 5 | Adeline's opponent count, Serra Ascendant, Marath, Painter's Servant's colour change, a partner exiled |
| Lacks the rule | 136 | colour identity, a commander to hand or library (CR 903.9b), cost changes and mana for commanders, mutate and meld, control changes, durations of a leaver (CR 800.4m), monarch, goad, voting, and 57 classes testing one card's own text |
| Skipped | 15 | a limited range of influence (CR 801; 6), AI and UI (6), XMage's internal player lists and a smoke test (2), an empty base (1) |

The ports are [`scenarios/commander.md`](../../crates/chancellor-of-the-spires/scenarios/commander.md)
3–10 and [`scenarios/multiplayer.md`](../../crates/chancellor-of-the-spires/scenarios/multiplayer.md),
with each refused or pending class listed under its file's *Pending*. Where
XMage and the CR differ, the port follows the CR: the 20-life bases (CR
903.7), a land commander played from the command zone (CR 305.1, 903.8),
and Duel Commander's one-partner rule, which is not in the CR. Porting
found one engine bug: combat damage was still assigned to a player who had
left (CR 800.4e).

**XMage's saved replays are not a corpus.** The server writes a gzipped,
Java-serialised `Game` and `GameStates` to `saved/<uuid>.game`
([GameReplay.java](https://github.com/magefree/mage/blob/master/Mage.Server/src/main/java/mage/server/game/GameReplay.java)).
The setting `saveGameActivated` is off by default, and its own config calls
it "not working correctly yet"
([config.xml](https://github.com/magefree/mage/blob/master/Mage.Server/config/config.xml)).
Rust can't read it, and nothing public collects it.

## 4. Checked and set aside

- **MTGO's local `Match_GameLog_<id>.dat` files.** Only the local player's
  own matches, in a .NET `BinaryWriter` layout
  ([mtgostats](https://github.com/lerljaku/mtgostats) describes it). The
  [mtgo-logs](https://github.com/SrLluvia/mtgo-logs) README (MIT) says it
  "does not say what you draw, when a spell resolves, when a creature dies,
  which land a fetchland found, or life totals". That is the same text
  PDBot uploads, with less around it. Useful only if someone plays MTGO
  Commander themselves.
- **MTG Arena.** The detailed log's `GREMessageType_GameStateMessage`
  carries `gameObjects`, `zones`, `players` and `turnInfo`, as the 17lands
  client reads it
  ([mtga_follower.py](https://github.com/rconroy293/mtga-log-client/blob/master/src/python/seventeenlands/mtga_follower.py),
  GPL-3.0). That is a full state per message, the richest format here.
  But it holds only the local player's own games, and Arena has no
  multiplayer: Brawl is 1v1, 25 life, no commander damage. That comes from
  [mtg.wiki's Brawl page](https://mtg.wiki/page/Brawl), a secondary
  source; I found no first-party statement. It is a second ground-truth
  source for the command zone and tax, but not for multiplayer.
- **17lands public datasets.** CC BY 4.0, Limited only (Premier,
  Traditional, Pick-Two drafts and Sealed). The replay data is "one row per
  turn" of aggregates
  ([public datasets](https://www.17lands.com/public_datasets)). No
  Commander, no Brawl, two players.
- **Cockatrice.** GPL-2.0. A replay is a protobuf `GameReplay` of
  `GameEventContainer`s
  ([game_replay.proto](https://github.com/Cockatrice/Cockatrice/blob/master/libcockatrice_protocol/libcockatrice/protocol/pb/game_replay.proto)).
  The event types are move, draw, reveal, shuffle, create token, set
  counter, create arrow and set active phase
  ([game_event.proto](https://github.com/Cockatrice/Cockatrice/blob/master/libcockatrice_protocol/libcockatrice/protocol/pb/game_event.proto)).
  Cockatrice enforces no rules: a "target" is an arrow a player drew, and
  life is a counter a player set. It records what people did, not what the
  rules made happen, so it can't check an engine. No public replay corpus
  found.
- **SpellTable.** Webcam play. Its page says players set life, infect and
  commander damage by hand ([spelltable.wizards.com](https://spelltable.wizards.com/)).
  I found no game log or export (search only, **not verified** against
  Wizards' support pages).
- **untap.in.** Not examined; it is a manual tabletop like Cockatrice, so
  the same objection applies (**not verified**).
- **Datasets.** The largest found is Playgroup's 860,000-plus Commander
  games ([about](https://playgroup.gg/about)): who sat, which commanders,
  who won, how it ended. Those are outcomes, not plays. No arXiv, Kaggle or
  Hugging Face dataset of Commander play-by-play turned up in one search.

## Ranked recommendation

1. **Fetch and parse the logsite's Commander formats.** This is the only
   multiplayer ground truth found, it costs no new infrastructure, and it
   is the existing parser plus four kinds of line. Commander damage totals
   are the first engine-checkable numbers a log has printed. The operator
   has said fetching is fine (2026-12-20, *Terms* above). Make the replay set up N players, 40 life, 100 cards, commanders
   in the command zone (CR 903.6) and leaving (CR 800.4a). That gives a
   Commander milestone of its own, a few dozen games, run card by card as
   replay-500 is.
2. **Port XMage's Commander and multiplayer tests into `scenarios/`.**
   578 targeted cases for exactly the rules the logs show only indirectly:
   commander tax, colour identity, a player leaving mid-effect, partners.
   Cheap, and each one is checked against the CR as it is ported.
3. **Forge simulation as a differential test.** This gives volume and full
   information (life, resolutions, zone changes, known decklists) once
   steps 1 and 2 have the rules in place. Pin it through nixpkgs, run
   seeded four-player games, write a second parser, and treat each
   disagreement as a CR question. Run one simulation first to confirm the
   output is parseable and stable.

Not worth building: MTGO local `.dat` files, Arena, 17lands, Cockatrice,
SpellTable and outcome-only datasets, for the reasons in section 4.
