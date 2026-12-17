# [convert-is-transform]

**Text:** "convert ~" (Goldbug, Starscream, Ratchet), "convert it" (Blitzwing, Cyclonus), "If you don't, convert it." (Slicer, Hired Muscle)

**Tree:** `Effect::Transform(objects)`, the node "transform ~" is

**Status:** settled (b107): converting a permanent turns it so its other face is up, and the rules for transforming apply to it just as to transforming (CR 701.28a). The Transformers rulings make them one game action for every other card: "Any triggered ability of another card that triggers whenever a permanent transforms will also trigger whenever a permanent converts", and an instruction to "transform" one of these cards converts it. So the tree keeps one node, and the round trip takes either word through one named equivalence, `syn::transform`. Converting is not turning face up or down (CR 701.28b), which no tree confuses with `Transform`
