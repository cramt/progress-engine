# [no-max-hand-size]

**Text:** "You have no maximum hand size." (Reliquary Tower), "Players have no maximum hand size." (Anvil of Bogardan, Folio of Fancies, Price of Knowledge, The Second Doctor)

**Tree:** `Static::NoMaxHandSize(<player>)`: `You`, or `Each` for "players"; rendered "you have" / "players have"

**Status:** settled (b102): CR 514.1, the active player discards down to their maximum hand size in the cleanup step, so the static says whose hand has none; "players" is every player (`Player::Each`, as "Players play with the top card of their libraries revealed" reads it). It was a unit static with "you" unsaid, so the four "Players have" lines had no tree; the rename is representation only for the 27 "you" trees (sed of the old unit name to `NoMaxHandSize(You)` over the previous snapshot, then a join on card and text: 0 other differences). "Your opponents have no maximum hand size" names no card and is refused (unit test `players_have_no_maximum_hand_size`). Siblings (grep of the b102 snapshot's unparsed lines for "no maximum hand size"): unread are Live Long and Prosper ("until your next turn": the effect form with a duration, whose tree is `Effect::NoMaxHandSize`), Marina Vendrell's Grimoire ("and don't lose the game for having 0 or less life") and Mordenkainen's emblem line.
