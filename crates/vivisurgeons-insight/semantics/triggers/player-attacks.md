# [player-attacks]

**Text:** "Whenever a player attacks one of your opponents", "Whenever an opponent attacks you", "Whenever a creature attacks you"

**Tree:** `Event::PlayerAttacks { who, at }`; `AttacksAnyOf` with one recipient

**Status:** settled: "Whenever [a player] attacks" triggers if one or more creatures that player controls are declared as attackers (CR 508.3d), and "Whenever [a creature] attacks [a player]" if it is declared attacking that player (CR 508.3a). `AttacksAnyOf` read only two or more recipients; "you attack" alone stays `YouAttack`
