# Multiplayer

A player leaving, turn order, and what a game of three or more does that
a duel doesn't. The engine plays free-for-all with every player in range
(CR 903.2, 806): XMage's tests of a limited range of influence (CR 801)
aren't ported.

### 1. A player who concedes takes their commander out of the command zone

**Cards:** [Isamaru, Hound of Konda]
**Board:** Three players, each with Isamaru as commander in the command
zone. P1's first turn, precombat main phase.
**Does:** P1 concedes.
**Then:** P1 has left the game and their Isamaru is gone from the command
zone. P2's and P3's stay. The next turn is P2's.
**Because:** CR 104.3a: a player who concedes leaves the game at once.
CR 800.4a: everything they own leaves with them, the command zone
included. CR 800.4k.
**Source:** XMage [`commander/FFA3/PlayerLeftTest.java`](https://github.com/magefree/mage/blob/33eab4774e183885fe97e97f134bb92291a0b7a2/Mage.Tests/src/test/java/org/mage/test/commander/FFA3/PlayerLeftTest.java), `TestCommanderRemoved`
**Engine:** runs today: `tests/xmage.rs`,
`a_player_who_leaves_takes_their_commander_from_the_command_zone`.

### 2. Turns go round in order, and pass over a player who left in someone else's turn

**Cards:** [Isamaru, Hound of Konda]
**Board:** Four players, turn order P1, P2, P3, P4. P1 casts Isamaru on
their first turn.
**Does:** A full round passes. Then, in P3's postcombat main phase, P1
concedes.
**Then:** The first round goes P2, P3, P4, P1. When P1 concedes, Isamaru
leaves the game: it isn't on the battlefield, in the command zone or in a
graveyard. P3's turn goes on, and the turns after it are P4, P2, P3, P4.
**Because:** CR 103.1: turns proceed in the default turn order. CR 800.4a:
a leaving player's permanents leave the game. CR 800.4k: a turn of a
player who has left doesn't begin.
**Source:** XMage [`cards/continuous/PlayerLeavesGameTest.java`](https://github.com/magefree/mage/blob/33eab4774e183885fe97e97f134bb92291a0b7a2/Mage.Tests/src/test/java/org/mage/test/cards/continuous/PlayerLeavesGameTest.java), `test_PlayerLeaveGame`, `test_PlayerLeaveGameWithOwnPermanent`
**Engine:** runs today: `tests/xmage.rs`,
`turns_go_round_in_order_and_pass_over_a_player_who_left`.

### 3. A turn goes on after its active player leaves

**Cards:** [Lightning Bolt]
**Board:** Four players. P1 controls a Mountain and has Lightning Bolt.
P2's turn, upkeep, P2 holding priority.
**Does:** P2 concedes. In the main phase of that turn P1 casts Lightning
Bolt at P3.
**Then:** It is still P2's turn, with no active player: priority goes to
P3, the next player in turn order. Bolt resolves and P3 is at 37. The next
turn is P3's.
**Because:** CR 800.4j: the turn continues without an active player, and
priority the active player would get goes to the next player in turn
order. CR 800.4a, 800.4k.
**Source:** XMage [`multiplayer/OpponentsLeftGameTest.java`](https://github.com/magefree/mage/blob/33eab4774e183885fe97e97f134bb92291a0b7a2/Mage.Tests/src/test/java/org/mage/test/multiplayer/OpponentsLeftGameTest.java), `test_OpponentsTurn_LeftActivePlayer`
**Unsure:** XMage also has Brineborn Cutthroat ("Whenever you cast a
spell during an opponent's turn") get its counter for the Bolt. Whether a
turn whose player has left is still "an opponent's turn" isn't settled by
CR 800.4j or CR 102.3, so the port doesn't assert it.
**Engine:** runs today: `tests/xmage.rs`,
`a_turn_goes_on_after_its_active_player_leaves`.

### 4. An "until end of turn" effect outlasts the player who made it

**Cards:** [Giant Growth], [Isamaru, Hound of Konda]
**Board:** Three players. P2's Isamaru is on the battlefield. P1's turn,
precombat main phase; P1 has Giant Growth and a Forest.
**Does:** P1 casts Giant Growth on P2's Isamaru, then concedes.
**Then:** Isamaru stays 5/5 for the rest of the turn, through the end
step, and is 2/2 on P2's turn.
**Because:** CR 800.4a: of the leaver's effects, only those giving them
control of something end. CR 611.2a, 514.2: "until end of turn" lasts
until the cleanup step.
**Source:** XMage [`cards/continuous/PlayerLeavesGameTest.java`](https://github.com/magefree/mage/blob/33eab4774e183885fe97e97f134bb92291a0b7a2/Mage.Tests/src/test/java/org/mage/test/cards/continuous/PlayerLeavesGameTest.java), `test_EndOfTurnMultiLeave` (a test-only boost there; Giant Growth here)
**Engine:** runs today: `tests/xmage.rs`,
`an_until_end_of_turn_effect_outlasts_the_player_who_made_it`.

### 5. An extra turn of a player who has left doesn't begin

**Cards:** [Time Warp]
**Board:** Three players. P1's fifth turn, five Islands, Time Warp in hand.
**Does:** P1 casts Time Warp targeting P2; it resolves. P2 then concedes.
**Then:** P2's extra turn doesn't begin. The next turns are P3, P1, P3.
**Because:** CR 500.7: the extra turn is added after this one. CR 800.4k:
a turn of a player who has left doesn't begin.
**Source:** none: XMage's multiplayer tests at `33eab477` have no extra
turn for a player who left. Written from the CR.
**Engine:** runs today: `tests/xmage.rs`,
`an_extra_turn_of_a_player_who_left_does_not_begin`.

### 6. A spell aimed only at a player who left doesn't resolve

**Cards:** [Lightning Helix]
**Board:** Three players. P1's second turn, a Mountain and a Plains,
Lightning Helix in hand.
**Does:** P1 casts Lightning Helix at P2 and passes. P2 concedes in
response.
**Then:** Helix doesn't resolve: P1 gains no life (40) and it goes to
P1's graveyard. P3 is untouched.
**Because:** CR 800.4a: P2 is gone. CR 608.2b: a spell whose every target
is illegal doesn't resolve, and none of its effects happen.
**Source:** XMage [`multiplayer/PlayerDiedStackTargetHandlingTest.java`](https://github.com/magefree/mage/blob/33eab4774e183885fe97e97f134bb92291a0b7a2/Mage.Tests/src/test/java/org/mage/test/multiplayer/PlayerDiedStackTargetHandlingTest.java), `TestDeadPlayerIsNoLongerValidTarget`
**Disagrees:** XMage starts each player at 3 life so the first Helix kills
and the second has no legal target. The rule is the same here with a
concession in place of the kill.
**Engine:** runs today: `tests/xmage.rs`,
`a_spell_aimed_only_at_a_player_who_left_does_not_resolve`.

### 7. Combat damage isn't assigned to a player who left

**Cards:** [Isamaru, Hound of Konda]
**Board:** Three players. P1's Isamaru, their commander, attacks P2
unblocked.
**Does:** In the declare blockers step, P2 concedes.
**Then:** Isamaru assigns no combat damage: P2's life stays 40, no
commander damage is counted, and P3 is untouched.
**Because:** CR 800.4e: combat damage that would be assigned to a player
who has left the game isn't assigned. CR 903.10a counts only damage dealt.
**Source:** XMage [`multiplayer/PlayerLeftGameRangeAllTest.java`](https://github.com/magefree/mage/blob/33eab4774e183885fe97e97f134bb92291a0b7a2/Mage.Tests/src/test/java/org/mage/test/multiplayer/PlayerLeftGameRangeAllTest.java), `TestPlayerDiesDuringFirstStrikeDamageStep` (there the player dies to first-strike damage before regular damage)
**Engine:** runs today: `tests/xmage.rs`,
`combat_damage_is_not_assigned_to_a_player_who_left`. This port found
that the engine still assigned the damage.

### 8. A blocked trampler assigns nothing to a player who left

**Cards:** [Garruk's Companion], [Isamaru, Hound of Konda]
**Board:** Three players. P1's Garruk's Companion (3/2, trample) attacks
P2 and is blocked by P2's Isamaru.
**Does:** In the declare blockers step, P2 concedes, and Isamaru leaves
the game with them.
**Then:** The Companion is still blocked, with no blocker left. It
assigns no damage, and none goes past to P2, whose life stays 40.
**Because:** CR 800.4e. CR 702.19e: a blocked trampler with no blockers
assigns all its damage to the player it attacks, and here there is no
such player to assign it to.
**Source:** as 7.
**Engine:** runs today: `tests/xmage.rs`,
`a_trampler_assigns_nothing_to_a_player_who_left`.

## Pending: XMage's multiplayer tests for rules the engine lacks

Classes at `33eab477` under [`Mage.Tests/src/test/java/org/mage/test/`](https://github.com/magefree/mage/blob/33eab4774e183885fe97e97f134bb92291a0b7a2/Mage.Tests/src/test/java/org/mage/test).
None is a test yet.

- **Control ending when a player leaves** (CR 800.4a, 800.4c):
  `multiplayer/PlayerLeftGameRangeAllTest` and `PlayerLeftGameRange1Test`
  (Control Magic, Confiscate, Act of Treason, Legerdemain),
  `multiplayer/ControlChangeTest`, `multiplayer/AngelOfSerenityTest`.
  Every control change is refused (`Effect::GainControl`, Control).
- **Durations tied to a player who left** (CR 800.4m):
  `cards/continuous/PlayerLeavesGameTest` (the until-your-next-turn
  cases), `cards/continuous/EndOfTurnMultiOpponentsTest`
  (`test_UntilYourNextTurnMulti_Leaved`; Eye of Doom refused at With),
  `cards/single/msc/AvengeMultiplayerTest`. XMage's comment calls the
  rule 800.4k; the pinned CR numbers it 800.4m.
- **What a player who left did** (CR 800.4i): `multiplayer/OpponentsLeftGameTest`
  (Blazing Sunsteel refused at "a filter with alternatives"; Notorious
  Throng breaks Insight; Silence refused at a cast restriction),
  `multiplayer/PlayerLeftGameConditionsTest`, `PlayerLeftGameLKITest`,
  `PlayerLeftGameTokensTest`, `ChoosePlayerLeftGameTest` (CR 800.4g–h;
  Hithlain Rope breaks Insight, Fact or Fiction runs),
  `cards/single/lea/BalanceMultiplayerTest` (Balance refused at With).
- **Each opponent, each other player** (CR 101.4): `cards/single/ons/SyphonMindTest`
  (refused at `Player::EachOtherPlayer`), `cards/single/fra/GarrukVeiledButcherTest`,
  `cards/single/otj/HollowMarauderTest`, `cards/single/snc/ObNixilisTheAdversaryTest`,
  `cards/single/ths/GrayMerchantOfAsphodelTest` (refused at "X as
  Devotion"), `multiplayer/PrimordialTest` and `commander/FFA3/PrimordialTest`
  (Diluvian Primordial refused at `Effect::ForEach`).
- **Reversing the turn order** (CR 101.4, 103.1): `cards/single/c19/AeonEngineTest`;
  Aeon Engine breaks Insight at "the". stack-and-priority.md 1 waits on
  the same.
- **Monarch, goad, voting, attacking several players** (CR 726, 701.15,
  701.38, 506.2): `cards/designations/MonarchTest` (Thorn of the Black
  Rose refused at `Effect::Designation`), `cards/abilities/keywords/GoadTest`
  (Geode Rager refused at `Effect::ActionOn`), `multiplayer/VotingTest`,
  `multiplayer/MyriadTest`, and the single-card classes that read them.
- **Winning and losing** (CR 104.2–104.3): `multiplayer/PlayerWinsTest`
  (Laboratory Maniac refused at Replacement, Approach of the Second Sun at
  `Effect::If`, Platinum Angel at "a static ability of several parts"),
  `cards/single/who/EverybodyLivesTest`.
