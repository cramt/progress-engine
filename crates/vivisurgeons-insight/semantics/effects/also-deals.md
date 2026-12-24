# [also-deals]

**Text:** "If the gift was promised, ~ also deals 3 damage to that creature's controller" (Blooming Blast; also Heated Argument, Kami's Flare, Misthios's Fury, Ravaging Blaze, Rending Flame)

**Tree:** a plain `Damage`; "also" leaves no node. Rendered with an optional "also" after the source (`syn::also`), and the "deals 1 damage to any target and 1 damage to you" join skips that slot with the verb

**Status:** settled (b121): "also" says only that a damage was dealt before; the second damage is its own event either way, and the condition before it already says when it happens. Only after a named source ("~", "this creature"): after a bare "it" it is refused, because "If this spell was kicked, it also deals 4 damage to target player or planeswalker" (Goblin Barrage; also Repulsor Blast) means the spell, and the nearest-fit binder takes "it" for the creature the first damage was dealt to (near miss in `round_b121::also_deals_is_a_damage`). Unread: those two, until "it" after a damage can bind the damage's source.
