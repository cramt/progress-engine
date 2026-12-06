# [target-before-copy]

**Text:** "Each other creature becomes a copy of target nonlegendary creature until end of turn" (Mirrorweave)

**Tree:** `Choose(Objects(target))` before the `BecomesCopy`, whose `of` names it back and whose "other" is `OtherThan` it ([other-than-copied]); rendered "choose target nonlegendary creature. Each creature other than it becomes a copy of it", taking the Oracle sentence through one named rewrite (`syn::target_before_copy`)

**Status:** settled (b84): the target is chosen as the spell is cast (CR 601.2c), and the creatures that become the copy are the ones other than what they copy, as Naga Fleshcrafter's "that creature" reads; a spell is no creature, so a bare `State(Other)` there excluded nothing (b75 overseer finding). Only an `Each` with "other" copying a target: "Each creature becomes a copy of target creature" keeps its target in place (near miss). 1 corpus tree
