# [also-imperative]

**Text:** "If X is 10 or more, also create X 4/4 white Angel creature tokens with flying and vigilance" (Finale of Glory)

**Tree:** the plain `If { order: Leading, cond, then }`; "also" leaves no node. The renderer offers an optional "also" after the leading condition's comma (`syn::also`).

**Status:** settled (b140): as in [also-deals], "also" says only that an effect came before; the clause after the condition is its own effect either way, and the condition already says when it happens. Only right after a leading "If …," with no leading "instead", which replaces what came before ("If you control a Wizard, instead also draw two cards" is no `Instead`, near miss in `round_nine_b::also_after_a_leading_if_leaves_no_node`, which fails when "also" is taken after "instead"). Moment of Glory and Dark Dabbling read too, once [other-never-the-card] keeps their "each other creature" off the spell and the drawn card. Unread: Beast Mode ("Also put … if this spell was cast using teamwork", a leading "Also" and a trailing condition). +3 abilities (Finale of Glory, b140 c7; Moment of Glory, Dark Dabbling, c8).
