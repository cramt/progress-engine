# [counter-both]

**Text:** "Counter all spells your opponents control and all abilities your opponents control." (Glen Elendra's Answer)

**Tree:** two `Counter { unless: None }`, one per object, as "Destroy target artifact and target enchantment" is two `Destroy` and "exile" two `Exile` (`object_list`). The renderer says the verb once (`syn::gapped`), as for those.

**Status:** settled (b159): one verb with two objects counters each. The second object must end the clause, so "Counter target spell and draw a card" stays one `Counter` and a `Draw` (near miss in `round_b159::counter_all_of_two_kinds`), and an "unless …" after the objects stays with the single-object `Counter` arm. "spell and ability" after "each" is `Noun::SpellOrAbility`, the union "spells and abilities" already read: Glen Elendra's count and Whirlwind Denial's "For each spell and ability your opponents control, counter it unless its controller pays {4}" (+1 ability, not aimed at).
