# [prevent-some-of-that-damage]

**Text:** "If a red source would deal damage to you, prevent 2 of that damage." (Sphere of Law and the four other Spheres), "If a source would deal damage to you, prevent 1 of that damage." (Urza's Armor, Orbs of Warding, Heart-Shaped Herb, Guardian Seraph, Protection of the Hekma, Sphere of Purity), "prevent X of that damage, where X is the number of creatures you control" (Shield of the Avatar), "you may prevent X of that damage, where X is …" (Battletide Alchemist)

**Tree:** `Effect::PreventOfThatDamage(Amount)` as the `instead` of the damage replacement ([damage-would-be-dealt]), beside `PreventThatDamage`; the renderer adds no "instead" (unparse.rs `prevents`, which looks through a `May` or `Where`)

**Status:** settled (b109): "Prevention effects use "prevent" to indicate what damage will not be dealt" (CR 615.1a); "prevent N of that damage" prevents that much of the event's damage and the rest is still dealt. A count more than the damage prevents it all. Near miss in `prevent_some_of_that_damage`: "prevent all of that damage" names no amount and is not read by this arm. Unread siblings that break elsewhere: "damage to you or a creature/permanent you control" (4 lines: the replacement's `recipients` stops at "or"), "prevent half that damage, rounded up/down" (Gisela, Blade of Goldnight, and one more), "would deal combat damage to you" (2), and two Auras' "Prevent X of that damage, where X is the amount of mana that player paid this way" (break at "that player paid").

---

**Text:** "If a source would deal damage to you or a permanent you control, prevent half that damage, rounded up." (Gisela, Blade of Goldnight), "The next time a source of your choice would deal damage to you this turn, prevent half that damage, rounded down." (Dark Sphere)

**Tree:** `PreventOfThatDamage(Half { of: ThatMany, round_up })`: half the replaced damage, rounded as said, prevented

**Status:** settled (b112): the same prevention of part of the damage, its amount half the event's (CR 107.1a, a number the effect makes is rounded as it says). The rounding is required (near miss in unit test `prevent_half_that_damage`). Unread: "it deals half that damage, rounded down, … instead" (Ghosts of the Innocent)

---

**Text:** "If a source would deal damage to you or a Hero you control, prevent all but 1 of that damage." (Hyperion, Supreme Hero; Ajani Steadfast's emblem; Temple Altisaur)

**Tree:** `PreventOfThatDamage(Minus(ThatMany, N(1)))`: the replaced damage less the number kept, prevented; rendered "prevent all but 1 of that damage"

**Status:** settled (b112): the same prevention of part of the damage, the amount kept said instead of the amount prevented (unit test `prevent_half_that_damage`, with a near miss without "of that damage"). Unread: Forcefield (its "unblocked creature of your choice … combat damage" next time breaks first)
