# [cant-be-copied]

**Text:** "This spell can't be copied." (Choreographed Sparks, Display of Power, See Double)

**Tree:** `Static([Restrict { what: SelfRef, rule: CantBeCopied }])`, beside `CantBeCountered`

**Status:** settled (b121): to copy a spell is to put a copy of it onto the stack (CR 707.10); the rule forbids any effect doing so to this spell, as "can't be countered" forbids countering it. All three spells copy other spells themselves. Only the bare rule: "can't be copied by …" says more and is refused (near miss in `round_b121::this_spell_cant_be_copied`).
