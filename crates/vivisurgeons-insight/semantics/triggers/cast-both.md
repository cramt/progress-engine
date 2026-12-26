# [cast-both]

**Text:** "if you've cast both a creature spell and a noncreature spell this turn" (Eshki Dragonclaw, Fae Offering)

**Tree:** `And([DidThisTurn(Casts { who, what: A }), DidThisTurn(Casts { who, what: B })])`; the renderer says "both" and the verb once when both parts are casts by one player.

**Status:** settled (b141): true when each was cast this turn, in either order, by two different spells (a creature spell is never a noncreature spell, so one spell can't be both here). Only said positively: "you haven't cast both …" would be the negation of the `And`, not an `And` of two negations, and stays unread (near miss in `round_b141::cast_both_is_each_cast_this_turn`, which fails when the negated form is taken). Only these two lines in the corpus. +2 abilities.
