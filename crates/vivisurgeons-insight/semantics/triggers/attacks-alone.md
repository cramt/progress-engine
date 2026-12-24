# [attacks-alone]

**Text:** "Whenever a creature you control attacks alone", "Whenever a creature you control attacks a player alone" (Yuriko, Blade of the Mighty; Jiang Yanggu, Alone)

**Tree:** `AttacksAlone { what, at }`, apart from `Attacks`; `at` is the recipient said before "alone" (`Some(Player(APlayer))` for "a player"), `None` when none is

**Status:** settled: CR 506.5, the only creature declared as an attacker. "attacks a player alone" (b121) is that attack, made against a player rather than a planeswalker or battle, the same recipient field `AttacksUnblocked` has; the `AttacksAnyOf` arm refuses a recipient followed by "alone", and a recipient without "alone" stays `AttacksAnyOf` (near miss in `round_b121::attacks_a_player_alone`).
