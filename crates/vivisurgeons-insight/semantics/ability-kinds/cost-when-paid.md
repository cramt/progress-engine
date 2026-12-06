# [cost-when-paid]

**Text:** "As an additional cost to cast this spell, you may sacrifice one or more creatures. When you do, copy this spell for each creature sacrificed this way."

**Tree:** `Static::OptionalAdditionalCostWhenPaid { cost, then }`, one node for the line

**Status:** settled: CR 603.12, "When you do" is a reflexive trigger, here on paying the optional cost as the spell is cast; it lives on the same line as the cost it watches, so one node holds both. The copies are of this spell (`SelfRef`)
