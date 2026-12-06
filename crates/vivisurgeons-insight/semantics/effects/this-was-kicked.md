# [this-was-kicked]

**Text:** "If this creature was kicked, it enters with two +1/+1 counters on it" (Academy Drake and 26 more)

**Tree:** `Static::If { cond: WasKicked, then: [EntersWithCounters { what: SelfRef, … }] }`

**Status:** settled (b31): "this creature was kicked" is the same `WasKicked` as "this spell was kicked" ("this [descriptor]" is the card, CR 700.7); the counters are the replacement the trailing "enters with … if …" already reads, said with its condition first
