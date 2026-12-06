# [extra-turn]

**Text:** "Take an extra turn after this one", "Target player takes two extra turns after this one" (Time Stretch), "After that turn, that player takes an extra turn" (Emrakul, the Promised End)

**Tree:** one `Effect::ExtraTurn { who, n, after: TurnRef }`, `ThisOne` or `That`; `Gift::ExtraTurn` stays the gift's own

**Status:** settled: CR 500.7, an effect adds the turns directly after the specified turn as it resolves; the one-off variant for "after that turn" is gone, it is `after: TurnRef::That`
