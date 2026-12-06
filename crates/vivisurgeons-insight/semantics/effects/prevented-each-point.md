# [prevented-each-point]

**Text:** "Put a -1/-1 counter on this creature for each 1 damage prevented this way" (Phyrexian Hydra, Vigor, Immortal Coil, Hostility), "the damage prevented this way" (Purity)

**Tree:** `Effect::Repeat { times: DamagePrevented, .. }` for "for each 1 damage …", leading or trailing (named rewrite `syn::each_point_prevented`), and the verb's own amount `n: DamagePrevented` when the one clause is a counter placement or a token creation ([for-each-is-the-amount]: Phyrexian Hydra's counters, Hostility's tokens); `Amount::DamagePrevented` after "equal to"

**Status:** settled (b54): once per point of damage prevented, wherever the "for each" stands, as the leading form already read. Only "for each 1 damage": "for each 2 damage" is refused. Amended b81: N counters or tokens for N points are one placement or one creation, as any "for each" count is, so 10 trees lost their `Repeat` (Phyrexian Hydra, Vigor, Stormwild Capridor, Brace for Impact, Sacred Boon, Test of Faith, Scars of the Veteran, Temper, Hostility, Inkshield); Immortal Coil's exile of a card per point keeps it
