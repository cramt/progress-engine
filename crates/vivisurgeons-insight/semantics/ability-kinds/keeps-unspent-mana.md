# [keeps-unspent-mana]

**Text:** "You don't lose unspent green mana as steps and phases end." (Omnath, Locus of Mana, Fangorn), "You don't lose unspent red mana …" (Electro, Ashling, Leyline Tyrant), "Players don't lose unspent mana as steps and phases end." (Upwelling)

**Tree:** `Static::KeepsMana { who, color }`, `color: None` for mana of any color. The effect "Until end of turn, you don't lose this mana …" stays `Effect::KeepsMana` under a `During`.

**Status:** settled (b96): CR 106.4 empties each player's mana pool at the end of each step and phase; while the static applies, that player's mana of that color stays. A static can only keep unspent mana, so it has no "this mana" form (that is the effect's, for what its ability just added). Named rewrite `syn::each_player_verb`: "Players don't lose" is "each player doesn't lose", `Player::Each` said of every player together, as `syn::each_player` does without a verb. Unread siblings: Omnath's "~ gets +1/+1 for each unspent green mana you have" (an amount of mana in the pool), Kruphix and Horizon Stone's "If you would lose unspent mana, that mana becomes colorless instead" (a replacement).
