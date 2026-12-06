# [state-trigger]

**Text:** "When you control no Islands, sacrifice this creature", "When there are no creatures on the battlefield, sacrifice this enchantment", "When there are four or more page counters on this artifact, exile it" (Mazemind Tome)

**Tree:** `Trigger::State(condition)`: no event, a condition read to the comma, tried only when no event reads; rendered "when" + the condition, so it takes no named rewrite

**Status:** settled: CR 603.8, a state trigger triggers when a game state is true, not on an event, and not again until it has left the stack
