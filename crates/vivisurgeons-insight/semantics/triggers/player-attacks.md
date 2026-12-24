# [player-attacks]

**Text:** "Whenever a player attacks one of your opponents", "Whenever an opponent attacks you", "Whenever a creature attacks you"

**Tree:** `Event::PlayerAttacks { who, at }`; `AttacksAnyOf` with one recipient

**Status:** settled: "Whenever [a player] attacks" triggers if one or more creatures that player controls are declared as attackers (CR 508.3d), and "Whenever [a creature] attacks [a player]" if it is declared attacking that player (CR 508.3a). `AttacksAnyOf` read only two or more recipients; "you attack" alone stays `YouAttack`

---

**Text (b125):** "Whenever an opponent attacks you while you're the monarch" (Emberwilde Captain), "Whenever an opponent attacks one or more planeswalkers you control" (Mila, Crafty Companion), "Whenever an opponent attacks you and/or one or more planeswalkers you control" (Cunning Rhetoric)

**Tree:** `PlayerAttacks { who: AnOpponent, at: [<recipients>] }`, `at` a list of players and planeswalker or battle groups (empty: anything); never `AttacksAnyOf` with a player as the attacking object

**Status:** settled (b125): the attacker is the player, so the event happens once per attack declaration however many creatures attack. Emberwilde Captain's ruling: it "triggers once for each player who attacks you, no matter how many creatures they attack with beyond the first" and "won't trigger if an opponent attacks only planeswalkers you control and not you". A "while" after the recipients is the trigger's condition, as for an object's attack. Only a player, a planeswalker or a battle is a recipient here (CR 508.1b); near miss in `round_nine_d::an_opponent_attacks_is_the_player_attacking`: "attacks a creature you control while you're the monarch" is not this event (fails when the planeswalker/battle check is dropped). Unread: Jolene, the Plunder Queen "attacks one or more of your opponents, that attacking player creates"; Suppressor Skyguard "if that player has another opponent who isn't being attacked"; Struggle for Project Purity "attacks you with one or more creatures, that player gets twice that many rad counters".
