# [state-after-state]

**Text:** "Whenever you attack, target attacking equipped creature gains menace until end of turn." (Item Shopkeep)

**Tree:** `alts: [[State(Attacking), State(Equipped), Type("creature")]]`: both states of one object, as "target attacking modified creature" already reads `[State(Attacking), State(Modified)]`.

**Status:** settled (b138): "enchanted" and "equipped" are a state only after a quantifier or a verb of being ("target", "each", "that's" …), since a bare "equipped creature" is the one this Equipment equips (`Quant::Equipped`). They are now a state also after another state word that itself follows such a quantifier. A leading "Attacking equipped creature" with no quantifier is not read as the state (near miss `round_b138::a_state_after_a_state`). +1 ability (Item Shopkeep, milestone).
