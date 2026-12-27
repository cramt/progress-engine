# [damage-plus-amount]

**Text:** "it deals that much damage plus an amount of damage equal to the number of fire counters on this enchantment instead" (Fated Firepower), "it deals that much damage plus X instead" (Taii Wakeen, Perfect Shot), "instead it deals that much damage plus X, where X is ~'s power" (Hawkeye, Young Avenger)

**Tree:** the replacement's `ThatDamage { n: Sum(ThatDamage, a) }`, where `a` is the measure after "equal to", or `X` (the activated ability's {X}, or the `Where` that wraps the `ThatDamage` and says what X is). A number after "plus" stays `Plus(ThatDamage, k)` (Torbran, [replacement-source]).

**Status:** settled (b146): the replacement modifies the event it replaces (CR 614.1a), so the source deals the replaced amount with the added amount on top, to the same recipient; the added amount is counted as the replacement applies, like any amount an effect needs (CR 608.2h). "an amount of damage equal to" names the addend, the way "life equal to" names a gain's amount; it adds no node. Near miss in unit test `damage_plus_an_amount_adds_the_measure`: "plus 2" keeps `Plus`.
