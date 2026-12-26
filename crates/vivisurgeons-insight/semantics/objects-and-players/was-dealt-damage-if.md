# [was-dealt-damage-if]

**Text:** "Exile target creature. If it was dealt damage this turn, create a Clue token." (Sold Out), "At the beginning of each end step, if this creature was dealt damage this turn, put a +0/+1 counter on it." (Wall of Resistance)

**Tree:** `Condition::Is { what: <subject>, filter: { posts: [WasDealtDamageThisTurn { by: None, combat }] } }`: the post "target creature that was dealt damage this turn" already is, said of the condition's subject. "was dealt combat damage this turn" sets `combat`. Rendered "<subject> was dealt [combat] damage this turn".

**Status:** settled (b137): no new node, the object post holds of the subject. Sold Out's "it" is the exiled target as it last existed on the battlefield, the `Let`'s binder, as every "exile it. If it …" tree reads (CR 608.2h: "if it's no longer in that zone, or if the effect has moved it from a public zone to a hidden zone, the effect uses the object's last known information"). Only "by" no source: "dealt damage by a creature this turn" is refused (near miss in `round_b137::if_it_was_dealt_damage_this_turn`). +2 abilities. Unread: Antagonism's "unless one of their opponents was dealt damage this turn" (a player subject).
