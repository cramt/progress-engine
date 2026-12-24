# [attacks-alone]

**Text:** "Whenever a creature you control attacks alone", "Whenever a creature you control attacks a player alone" (Yuriko, Blade of the Mighty; Jiang Yanggu, Alone)

**Tree:** `AttacksAlone { what, at }`, apart from `Attacks`; `at` is the recipient said before "alone" (`Some(Player(APlayer))` for "a player"), `None` when none is. `at` scopes the "only": with `None` the creature is the only one declared as an attacker; with `Some(r)` it is the only one declared as an attacker attacking `r`

**Status:** settled: `at: None` is CR 506.5, "the only creature declared as an attacker during the declare attackers step". `at: Some(r)` is weaker, by Jiang Yanggu, Alone's ruling: "A creature attacks a player alone if no other creatures are declared as attackers attacking that player. It doesn't matter if other creatures are declared as attackers attacking planeswalkers that player controls, battles they protect, or other players." So with one creature attacking the opponent and another attacking their planeswalker, Yuriko's trigger fires for the first; an engine must not lower the `Some` form as exalted's 506.5 check (Chancellor lowers only exalted's own `AttacksAlone`, never this event). The `AttacksAnyOf` arm refuses a recipient followed by "alone", and a recipient without "alone" stays `AttacksAnyOf` (near miss in `round_b121::attacks_a_player_alone`).
