# [didnt-enter-this-turn]

**Text:** "At the beginning of your end step, if this creature didn't enter the battlefield this turn, return it to its owner's hand." (Cactuar)

**Tree:** `Not(DidThisTurn(Enters { what, under: None, state: None }))`, the negation of "this land entered this turn" (`DidThisTurn(Enters { .. })`). Rendered "<what> didn't enter [the battlefield] this turn" in `not_condition`.

**Status:** settled (b138): no new node; the condition holds when no event of the object entering happened this turn. Only with no controller: "didn't enter the battlefield under your control this turn" is refused (near miss `round_b138::didnt_enter_this_turn`). +1 ability (Cactuar, milestone). Unread: Let the Galaxy Burn's object post "each creature that didn't enter this turn".
