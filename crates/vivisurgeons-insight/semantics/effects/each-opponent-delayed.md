# [each-opponent-delayed]

**Text:** "when each opponent casts their first spell of the game, counter that spell …"

**Tree:** `ForEach { opponents, [DelayedWhen { Casts { who: That, … } }] }`

**Status:** settled: a delayed trigger triggers once (CR 603.7b), and Chancellor of the Annex's ruling has it trigger for each opponent, so it is one per opponent
