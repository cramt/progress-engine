# [any-time]

**Text:** "Until end of turn, any time you could activate a mana ability, you may pay 1 life. If you do, add {C}.", "Until end of turn, you may pay {1} any time you could cast an instant. If you do, prevent the next 1 damage …"

**Tree:** `Effect::AnyTime { who, window, cost, then, dur }`, `AnyTimeWindow::{ManaAbility, Instant}`

**Status:** settled: the player may pay again and again in the window (CR 605.3a for a mana ability, CR 117.1a for an instant) for the duration; each payment does `then` once. The window before or after the cost is one tree
