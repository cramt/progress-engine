# [delayed-next]

**Text:** "When you next cast an instant or sorcery spell this turn, copy that spell."

**Tree:** `DelayedNext { event, dur: ThisTurn, then }`

**Status:** settled: CR 603.7b, a delayed trigger triggers once unless it has a stated duration such as "this turn", so "next … this turn" is once and within the turn, which neither `DelayedWhen` (once, any time) nor `During { ThisTurn, DelayedWhen }` (each time this turn) says. "That spell" stays a plain back-reference to the event's spell, as in `DelayedWhen` (Pyromancer's Goggles): open
