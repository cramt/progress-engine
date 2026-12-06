# [damage-as-though-had]

**Text:** "As long as you have 0 or less life, all damage is dealt to you as though its source had infect" (Phyrexian Unlife), "All damage is dealt as though its source had wither" (Everlasting Torment)

**Tree:** `Static::DamageAsThoughSourceHad { to, keyword }`: `to` the player the damage is dealt to (`None`: anything), the keyword whose damage results it takes

**Status:** settled (b70): CR 120.3 gives damage its results by what its source has (120.3b infect to a player, 120.3d wither or infect to a creature), and the static says every source counts as having it, not that any source gains it: a source's other abilities and characteristics are untouched, and it works for sources off the battlefield (Everlasting Torment's ruling, "Wither works everywhere"). 2 corpus abilities, both new
