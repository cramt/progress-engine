# [cant-block-with]

**Text:** "Your opponents can't block with creatures with even mana values." (Void Winnower), "Your opponents can't attack with creatures"

**Tree:** `Static::Restrict { what: <the group> + Controller(player), rule: CantBlock | CantAttack }`, as "Creatures with even mana values your opponents control can't block" is. Named rewrite: the renderer says either (`syn::block_with`)

**Status:** settled (b51): a player blocks (CR 509.1a) and attacks (CR 508.1a) only with creatures they control, so the rule is those creatures'. Only a plural group with no controller of its own, and only you, each player or your opponents: "can't block with this creature" is not this, nor "with more than one creature" (Mirri, Weatherlight Duelist), a count of blockers
