# [starting-life]

**Text:** "if you have at least 10 life more than your starting life total", "As long as your life total is less than or equal to half your starting life total", "if a player's life total is less than or equal to half their starting life total"

**Tree:** `AmountIs { LifeTotal(You), Ge, Plus(StartingLifeTotal(You), 10) }`; `HalfUnrounded(StartingLifeTotal(p))` as the value compared with

**Status:** settled: CR 119.1, each player's starting life total; a half compared with is exact, since CR 107.1a has an ability say how to round only a number it generates, so `Half`'s rounding is not said. "Their" is the player whose life total is compared, `Player::That` ([that-player-in-effect]). Ayli, Righteous Valkyrie, Leyline of Hope, Bhaal, Anya, Game Over (13 corpus abilities)

---

**Text:** "~ gets an additional +5/+5 as long as your life total is at least 10 greater than your starting life total." (Elenda, Saint of Dusk)

**Tree:** `AmountIs { LifeTotal(You), Ge, Plus(StartingLifeTotal(You), 10) }`, the tree "you have at least 10 life more than your starting life total" has; the round trip accepts either wording through the named rewrite [life-more-than-starting] (`syn::life_more_than_starting`)

**Status:** settled (b153): both say the player's life total compared with their starting life total (CR 119.1) plus N; "your life total is" and "you have … life" are one number. Your own starting life total only: "… greater than an opponent's starting life total" is refused (unit test `life_total_at_least_greater_than_starting`). The only other unparsed line with the comparison, Angel of Destiny, reads it already and breaks after it ("each player this creature attacked this turn loses the game")
