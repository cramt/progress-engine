# [opening-hand]

**Text:** "If this card is in your opening hand, you may begin the game with it on the battlefield" (the Leylines, Quicksilver), Gemstone Caverns' "… and you're not the starting player … with a luck counter on it. If you do, …", "You may reveal this card from your opening hand. If you do, …" (the Chancellors, Providence)

**Tree:** `Ability::OpeningHandAction`, a sibling of Static, Activated and Triggered, whose action is `BeginOnBattlefield { not_starting_player, counters, if_you_do }` (CR 103.6a) or `Reveal(what it sets up)` (CR 103.6b); "the first upkeep" is `Whose::First`, the game's, and "your first main phase of the game" `PrecombatMain(YourFirst)`

**Status:** settled: CR 103.6, taken once the mulligan process is complete, before the first turn; no cost, no stack, no continuous effect. The opening-hand condition and the two static shapes it once had are gone; both actions are `OpeningHandAction`
