# Commander

### 1. Doctor's companion pairs only with a Time Lord Doctor, not any Doctor

**Cards:** [Clara Oswald], [Doctor Strange, Surgeon], [The Second Doctor]
**Board:** Deck construction: P1 designates two commanders.
**Does:** (a) Clara Oswald and Doctor Strange, Surgeon. (b) Clara Oswald
and The Second Doctor.
**Then:** (a) is refused: Doctor Strange is a Human Doctor Hero, not a
Time Lord Doctor. (b) is legal, and the deck's colour identity is Clara's
chosen colour plus white and blue.
**Because:** CR 702.124m: Doctor's companion needs "a legendary Time Lord
Doctor creature card that has no other creature types"; the reminder text
"if the other is the Doctor" is shorthand for that. CR 702.124c,
CR 903.4: the identity is the two commanders' combined.
**Source:** [TR&CI 225: How Does Doctor's Companion Work (Or Not) w/ Doctor Strange, Doctor (And Other Doctors)](https://www.youtube.com/watch?v=FU2rQmOx0GQ)
**Engine:** partner is read as a keyword; Doctor's companion and Clara's
"choose a color before the game begins" are not, and `deck::read`
validating a pair is a separate question from the game.

### 2. A preparation card is only its creature for deck rules, so its prepare spell can be banned or duplicated

**Cards:** [Emeritus of Ideation // Ancestral Recall], [Grave Researcher // Reanimate], [Reanimate]
**Board:** Deck construction for Commander.
**Does:** P1's deck has Emeritus of Ideation, Grave Researcher and
Reanimate.
**Then:** It is legal: Ancestral Recall's ban doesn't touch Emeritus of
Ideation, and Grave Researcher and Reanimate have different names.
**Because:** CR 723.4: in every zone a preparation card has only its
normal characteristics, its name among them. CR 903.5b: singleton is by
English name. Scryfall reports Emeritus of Ideation legal in Commander.
**Source:** [TR&CI 218: Prepared Deep Dive - A Comprehensive Guide of 20+ Rules & Card Interactions w/ Prepared](https://www.youtube.com/watch?v=Hz8RnBvXXtQ)
**Engine:** deck construction, not the game: `scryfall check` and
`deck::read` would assert it.

### 3. Each partner is cast from the command zone, the second without the first's tax

**Cards:** [Thrasios, Triton Hero], [Ishai, Ojutai Dragonspeaker]
**Board:** Two players, 40 life each. P1's commanders are Thrasios and
Ishai, both in the command zone; P1's library is Islands, Forests and
Plains. P2 only plays lands.
**Does:** P1 plays a land each turn, casts Thrasios on their second turn
and Ishai on their fourth.
**Then:** Thrasios costs {G}{U} and Ishai {2}{W}{U}: neither pays tax,
each is on the battlefield and each has been cast from the command zone
once. The command zone is empty.
**Because:** CR 903.8: tax counts the times *this* commander was cast from
the command zone. CR 702.124d: with partners, ignore how many times the
other one was cast.
**Source:** XMage [`commander/duel/DuelCommanderOneCommanderCastTest.java`](https://github.com/magefree/mage/blob/33eab4774e183885fe97e97f134bb92291a0b7a2/Mage.Tests/src/test/java/org/mage/test/commander/duel/DuelCommanderOneCommanderCastTest.java), `testNormalCommanderCanCastBothPartners`
**Disagrees:** the class's other three tests check Duel Commander's own
rule that only one of two partners may be cast from the command zone. That
rule is the Duel Commander committee's, not the CR's, and isn't ported.
**Engine:** runs today: `tests/xmage.rs`,
`partners_are_each_cast_from_the_command_zone_without_the_others_tax`.

### 4. A bolted commander goes home and costs {2} more, and its partner's cost doesn't move

**Cards:** [Thrasios, Triton Hero], [Ishai, Ojutai Dragonspeaker], [Lightning Bolt]
**Board:** Two players, 40 life. P1's commanders are Thrasios and Ishai.
P2's library is Mountains and Lightning Bolts.
**Does:** P1 casts Thrasios on their second turn. On P2's second turn P2
casts Lightning Bolt at it; it dies and P1 chooses to put it into the
command zone. On P1's third turn they start casting Thrasios and Ishai.
**Then:** Thrasios is in the command zone, not the graveyard. It now costs
{2}{G}{U}, which P1's fourth turn pays; Ishai still costs {2}{W}{U}.
**Because:** CR 903.9a: a commander put into a graveyard since the last
state-based check may go to the command zone, a state-based action.
CR 903.8: {2} more for each earlier cast from the command zone.
CR 702.124d: the partner's count is its own.
**Source:** XMage [`commander/duel/DuelCommanderOneCommanderCastTest.java`](https://github.com/magefree/mage/blob/33eab4774e183885fe97e97f134bb92291a0b7a2/Mage.Tests/src/test/java/org/mage/test/commander/duel/DuelCommanderOneCommanderCastTest.java), `testCanRecastFirstCommander`; [`cards/continuous/CommandersCastTest.java`](https://github.com/magefree/mage/blob/33eab4774e183885fe97e97f134bb92291a0b7a2/Mage.Tests/src/test/java/org/mage/test/cards/continuous/CommandersCastTest.java), `test_CastToBattlefieldTwoTimes`
**Engine:** runs today: `tests/xmage.rs`,
`a_bolted_commander_goes_home_and_costs_two_more_but_its_partner_does_not`.

### 5. 21 combat damage from one commander loses the game with life to spare

**Cards:** [Isamaru, Hound of Konda]
**Board:** Two players, 40 life. P1's commander is Isamaru (a 2/2 for
{W}), cast on P1's first turn. P2 never blocks.
**Does:** Isamaru attacks P2 on each of P1's turns.
**Then:** After ten hits P2 has taken 20 commander damage and is at 20
life, still in the game. The eleventh makes it 22, and P2 loses at 18
life; P1 wins.
**Because:** CR 903.7: 40 life. CR 903.10a, 704.6c: 21 or more combat
damage from the same commander loses the game, a state-based action.
**Source:** XMage [`commander/duel/TeferiMageOfZhalfirTest.java`](https://github.com/magefree/mage/blob/33eab4774e183885fe97e97f134bb92291a0b7a2/Mage.Tests/src/test/java/org/mage/test/commander/duel/TeferiMageOfZhalfirTest.java), `testCommanderDamage`
**Disagrees:** XMage sets both players to 20 life first, so its 24 damage
would end the game by life as well (CR 704.5a). At CR 903.7's 40 only the
commander-damage rule ends it. Its Daxos of Meletis and Angelic Destiny
are refused (below), so Isamaru stands in.
**Engine:** runs today: `tests/xmage.rs`,
`twenty_one_combat_damage_from_one_commander_loses_with_life_to_spare`.

### 6. Partners' combat damage is counted apart, so 22 between them loses nothing

**Cards:** [Thrasios, Triton Hero], [Ishai, Ojutai Dragonspeaker]
**Board:** Two players, 40 life. P1's commanders are Thrasios (1/3) and
Ishai (1/1). P2 never blocks and casts nothing.
**Does:** Thrasios attacks P2 each turn from P1's third, and Ishai joins
from P1's fifth, until the two have dealt 22 between them.
**Then:** Thrasios has dealt 12 and Ishai 10. P2 is at 18 and still in the
game.
**Because:** CR 702.124d: for the 21-damage rule, each partner's damage is
counted separately. CR 903.10a.
**Source:** none: XMage's Commander and multiplayer tests at
`33eab477` have no partner commander-damage case. Written from the CR.
**Engine:** runs today: `tests/xmage.rs`,
`partners_combat_damage_is_counted_apart`.

### 7. An exiled commander may go home, and once declined it stays in exile

**Cards:** [Isamaru, Hound of Konda], [Swords to Plowshares]
**Board:** Two players, 40 life. P1's commander Isamaru is on the
battlefield. P2 has Swords to Plowshares and a Plains.
**Does:** P2 casts Swords to Plowshares at Isamaru. P1 is asked whether
to put it into the command zone, and declines.
**Then:** Isamaru stays in exile, and P1 isn't asked again for the rest
of the turn. P1, its controller, gains 2 life (42).
**Because:** CR 903.9a: the choice is offered only for a commander put
into exile since state-based actions were last checked, so it comes once.
Swords to Plowshares: "Its controller gains life equal to its power."
**Source:** XMage [`cards/single/c18/MythUnboundTest.java`](https://github.com/magefree/mage/blob/33eab4774e183885fe97e97f134bb92291a0b7a2/Mage.Tests/src/test/java/org/mage/test/cards/single/c18/MythUnboundTest.java), `test_FromExile` (accepting the move instead)
**Engine:** runs today: `tests/xmage.rs`,
`a_commander_exiled_may_go_home_and_declined_stays_in_exile`. Myth
Unbound itself is refused (below).

### 8. A land in the command zone is neither played nor cast

**Cards:** [Academy Ruins]
**Board:** Two players. P1's named commander is Academy Ruins, a legendary
land; P1's library is Islands.
**Does:** P1 has priority in their first main phase.
**Then:** P1 may play an Island from their hand. Nothing lets them play or
cast Academy Ruins from the command zone.
**Because:** CR 305.1: a land is played from its owner's hand. CR 903.8:
the command zone lets a commander be *cast*, and CR 305.9 says a land
can't be cast. CR 903.3: a commander must be a legendary creature,
Vehicle or Spacecraft card in the first place.
**Source:** XMage [`cards/continuous/CommandersCastTest.java`](https://github.com/magefree/mage/blob/33eab4774e183885fe97e97f134bb92291a0b7a2/Mage.Tests/src/test/java/org/mage/test/cards/continuous/CommandersCastTest.java), `test_PlayAsLandOneTime`, `test_PlayAsLandTwoTimes`
**Disagrees:** XMage plays Academy Ruins from the command zone. No rule
allows that; the CR's answer is that nothing can be done with it.
**Engine:** runs today: `tests/xmage.rs`,
`a_land_in_the_command_zone_is_neither_played_nor_cast`. The game does
not check CR 903.3 when it is set up; that is deck construction, below.

### 9. A planeswalker that "can be your commander" is refused

**Cards:** [Ob Nixilis of the Black Oath]
**Board:** XMage's default commander deck in every Commander test base.
**Does:** It is read.
**Then:** The engine refuses it at `CanBeCommander`, the static ability
"Ob Nixilis of the Black Oath can be your commander."
**Because:** CR 903.3a: such an ability changes deck construction, before
the game. Its loyalty abilities would then have to run too.
**Source:** XMage [`commander/duel/CastCommanderTest.java`](https://github.com/magefree/mage/blob/33eab4774e183885fe97e97f134bb92291a0b7a2/Mage.Tests/src/test/java/org/mage/test/commander/duel/CastCommanderTest.java), `testCastCommander`; [`commander/FFA3/PlayerLeftTest.java`](https://github.com/magefree/mage/blob/33eab4774e183885fe97e97f134bb92291a0b7a2/Mage.Tests/src/test/java/org/mage/test/commander/FFA3/PlayerLeftTest.java)
**Engine:** refused by name: `tests/xmage.rs`,
`a_planeswalker_that_can_be_your_commander_is_refused`, which fails
once the engine runs it. Cases 3 and 7 and multiplayer.md 1 test the same
rules with creature commanders.

### 10. A commander countered into its owner's hand is refused

**Cards:** [Isamaru, Hound of Konda], [Remand]
**Board:** Two players. P1 is casting Isamaru from the command zone. P2 has
Remand and two Islands.
**Does:** P2 casts Remand at the Isamaru spell; everyone passes.
**Then:** Remand would put Isamaru into P1's hand, and P1 may put it into
the command zone instead. The engine doesn't offer that choice, so it
refuses Remand at "a commander countered into a hand or library".
**Because:** CR 903.9b: a commander going to its owner's hand or library
may go to the command zone instead, a replacement effect. CR 903.8: a
commander then cast from the hand pays no tax and adds none.
**Source:** XMage [`cards/continuous/CommandersCastTest.java`](https://github.com/magefree/mage/blob/33eab4774e183885fe97e97f134bb92291a0b7a2/Mage.Tests/src/test/java/org/mage/test/cards/continuous/CommandersCastTest.java), `test_CastFromHandWithoutTaxIncrease`
**Engine:** refused by name: `tests/xmage.rs`,
`a_commander_remanded_is_refused`. The tax half needs the replacement
first.

## Pending: XMage's Commander tests for rules the engine lacks

Each names the XMage class at `33eab477` (paths under
[`Mage.Tests/src/test/java/org/mage/test/`](https://github.com/magefree/mage/blob/33eab4774e183885fe97e97f134bb92291a0b7a2/Mage.Tests/src/test/java/org/mage/test)), the rule and what the
engine refuses. None is a test yet.

- **Colour identity** (CR 903.4, 903.5c): `commander/CommanderColorIdentityTest`.
  Deck construction: `deck::read` doesn't check a deck against its
  commanders, so a scenario would assert a refusal that doesn't exist yet.
- **Commander legality** (CR 903.3): `commander/CommanderTypeTest` (a
  transformed commander's type). The game takes any card as a commander.
- **A commander to hand or library** (CR 903.9b): `commander/duel/CastCommanderTest`
  (`testCastCommanderAndUnexpectedlyAbsent`), `commander/duel/CommanderReplaceEffectTest`,
  `commander/duel/GlimpseOfTomorrowTest`, `cards/single/cmr/PromiseOfTomorrowTest`.
  Refused by name ("a commander put into a hand", "a commander put into a
  library", case 10); Unexpectedly Absent itself breaks Insight at "just".
- **Cost changes on a commander** (CR 601.2f, 903.8): `commander/duel/MythUnboundTest`
  and `cards/single/c18/MythUnboundTest` (Myth Unbound breaks Insight at
  "it's"), `commander/duel/KaradorGhostChieftainTest` (refused at "a
  filter over a kind of object"), `commander/duel/CommanderAffinityTest`,
  `cards/cost/modification/PayDelveFromCommandZoneTest`.
- **Mana only for commanders** (CR 106.6): `cards/single/cmr/JeweledLotusTest`
  (refused at "mana spent only on some other use (CR 106.6)"),
  `commander/duel/OpalPalaceTest` (refused at "a mana ability that also
  does With"), `cards/single/trc/QueensDiamondTest`.
- **Flash or alternative costs from the command zone** (CR 601.2b, 903.8):
  `commander/duel/TeferiMageOfZhalfirTest` (`castCommanderWithFlash`;
  Teferi refused at Modify), `commander/duel/CastBRGCommanderTest`,
  `commander/duel/CommanderManaReplacementTest`, `cards/continuous/CommandersCastTest`
  (modes, alternative costs, split, adventure and modal double-faced
  commanders), `cards/single/cmr/AkromasWillTest`, `cards/single/c20/DeflectingSwatTest`.
  Kestia's bestow and Patron of the Orochi's offering in
  `commander/duel/CastCommanderTest` are keywords the engine lacks.
- **Merged and melded commanders** (CR 903.3b–c, 903.9c):
  `commander/duel/CommanderMutateTest`, `cards/rules/CommanderMutateAndMeldTest`.
- **A commander's own triggers and conditions**: `commander/duel/NorinTheWaryTest`
  (Norin breaks Insight), `commander/duel/MairsilThePretenderTest`,
  `commander/duel/AnafenzaTest`, `commander/duel/YorvoLordOfGarenbrigOnCommandersTest`,
  `cards/cost/modaldoublefaced/ModalDoubleFacedCardsInCommanderTest`,
  and about 40 single-card classes under `cards/single/` whose cards
  read "your commander" or "a commander you control".
- **Restarting the game** (Karn Liberated's "Restart the game", no CR
  rule of its own):
  `cards/continuous/CommandersGameRestartTest`, `commander/duel/CastBRGCommanderTest`
  (`castCommanderAfterKarnUltimate`). Karn Liberated runs; a game
  restart does not.
