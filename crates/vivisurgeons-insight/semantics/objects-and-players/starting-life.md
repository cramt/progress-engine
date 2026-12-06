# [starting-life]

**Text:** "if you have at least 10 life more than your starting life total", "As long as your life total is less than or equal to half your starting life total", "if a player's life total is less than or equal to half their starting life total"

**Tree:** `AmountIs { LifeTotal(You), Ge, Plus(StartingLifeTotal(You), 10) }`; `HalfUnrounded(StartingLifeTotal(p))` as the value compared with

**Status:** settled: CR 119.1, each player's starting life total; a half compared with is exact, since CR 107.1a has an ability say how to round only a number it generates, so `Half`'s rounding is not said. "Their" is the player whose life total is compared, `Player::That` ([that-player-in-effect]). Ayli, Righteous Valkyrie, Leyline of Hope, Bhaal, Anya, Game Over (13 corpus abilities)
