# [static-gain-is-have]

**Text:** "Lands your opponents control with the chosen name lose all land types and abilities, and they gain \"{T}: Add one mana of any color.\"" (Alpine Moon)

**Tree:** `Static::HasAbility`, the same node as "have"; rendered "have", taking a static's printed "gain" before a quoted ability through one named rewrite (`syn::static_gain_is_have`)

**Status:** settled (b52): CR 611.3a, a static ability's continuous effect "isn't \"locked in\"; it applies at any given moment to whatever its text indicates", so what its objects "gain" they have while it applies; nothing in the tree could tell the two words apart. Only a quoted ability, in a static with no duration: "gain flying" in a static and "gain \"…\" until end of turn" are not read by it. Moves 0 trees
