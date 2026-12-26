# [flash-if]

**Text:** "You may cast this spell as though it had flash if you control a Human", "If there are three or more Lesson cards in your graveyard, you may cast this spell as though it had flash"

**Tree:** `Static::If { cond, [CastAsThoughFlash { who: You, what: SelfRef }] }` (the `who` field since e23392bd, b143)

**Status:** settled: a permission while the condition holds, checked as the spell is cast
