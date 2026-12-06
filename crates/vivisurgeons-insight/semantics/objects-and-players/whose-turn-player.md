# [whose-turn-player]

**Text:** "Cast this spell only during an opponent's turn. / Tap target creature that player controls. That creature deals damage equal to its power to the player." (Delirium)

**Tree:** `Controller(Active)`, `to: [Player(Active)]`; the tree as read stays in `Line::said` for the round trip

**Status:** settled (b57): a spell castable only during an opponent's turn names that opponent, and a "that player" or "the player" no line introduces is them: the player whose turn it is when the spell resolves, the active player (CR 102.1). Only when the spell's restriction is that window alone and the line names no player but you (lib.rs `whose_turn_player`, after `those_tokens`)
