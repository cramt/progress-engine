# [move-not-copy]

**Text:** "Copy target instant or sorcery spell, then return it to its owner's hand. You may choose new targets for the copy." (Narset's Reversal)

**Tree:** `Let { bind: [Objects { quant: Target { .. }, .. }], ability: Spell([Copy { what: Objects { quant: Introduced(0), .. }, may_choose_new_targets: true, .. }, Move { what: Objects { quant: Bound(0), .. }, to: OwnersHand, .. }]) }`: the "it" a move takes out of the stack is the spell copied

**Status:** settled (b119, the b118 review's finding): a copy of a spell in a zone other than the stack ceases to exist (CR 707.10a), so returning "it" to a hand means the original, and the copy stays on the stack and resolves. Before, "it" bound the copy (`With { Made }`), and the original resolved too. backref.rs drops a `Copy`'s made object from the candidates of a bare "it" (`Antecedent`, empty filter) whose verb is a `Move`, when another candidate fits. 1 tree moved. A counter, a tap or a new target can act on a copy on the stack, so they keep the nearest that fits: near miss in unit test `a_spell_returned_after_its_copy_is_the_spell_copied`, "then counter it" still binds the copy.
