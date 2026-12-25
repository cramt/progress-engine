# [player-who]

**Text:** "target player who was dealt combat damage by ~ this turn" (Hope of Ghirapur), "Each opponent who attacked you or a planeswalker you control this turn can't cast spells" (Unstable Glyphbridge)

**Tree:** `Player::Who { who, posts }`: the player `who` names, narrowed by the post; "who attacked X or Y this turn" is `Post::AttackedThisTurn(recipients)`

**Status:** settled: a player is never an object, so the narrowing rides on the player; read for `Post::WasDealtDamageThisTurn` (Hope of Ghirapur), `Post::AttackedThisTurn`, `Post::DidThisWay`, `Post::Not` (of `DidThisWay`), `Post::ControlsMoreThan`, `Post::Greatest`, `Post::WhoCant` and `Post::WhoDoesnt` (the eight posts at b137, in 30 `Who` nodes). "each player who searched a library this way" is the same node with `Post::DidThisWay` (b133 folded `Player::DidThisWay { who, did }` into it, 8 trees)
