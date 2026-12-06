# [players-skip]

**Text:** "Players skip their untap steps." (Stasis)

**Tree:** `Static::SkipStep(Untap(Each))`, the node of "Skip your draw step" with each player's step; a named rewrite, `syn::players_skip`

**Status:** settled (b34): skipping a step is a replacement of that step (CR 614.10), whoever's turn it is, so "players skip their untap steps" skips each player's untap step and the player is the step's own; `Whose::Each` holds that, and nothing else in the tree changes. 1 corpus ability
