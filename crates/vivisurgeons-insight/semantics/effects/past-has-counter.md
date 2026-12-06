# [past-has-counter]

**Text:** "if it had a -1/-1 counter on it", "if it had one or more counters on it", "if it had a counter on it"

**Tree:** `Past(HasCounter { kind })`, `kind: None` for any kind

**Status:** settled: as it was when the event happened (CR 603.10a); "a counter" and "one or more counters" both mean at least one (`syn::any_counters`). "If it had no counters on it", "if it had no time counters on it" is `Past(Not(HasCounter { kind }))`, as it was when it left (Unstoppable Slasher, Chronozoa, Deadly Grub, Lost Auramancers; b43)
