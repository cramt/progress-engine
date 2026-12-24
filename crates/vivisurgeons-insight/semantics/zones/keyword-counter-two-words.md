# [keyword-counter-two-words]

**Text:** "Put a first strike counter on it." (Heightened Reflexes, Momentum Rumbler, Sanctuary Smasher), "put a double strike counter on another target attacking creature" (Avenging Huntbonder, Mai, Jaded Edge)

**Tree:** `CounterKind::Named("first strike")`, `Named("double strike")`: one kind of keyword counter, whatever node carries it (`PutCounters` here)

**Status:** settled (b120): CR 122.1b lists the keyword counters, and first strike and double strike are the two of two words. `counter_kind` reads "strike" after "first" or "double" and no other word, so every counter reader takes them; [counter-choice]'s list had this rule to itself before, and now uses `counter_kind`. Near miss in unit test `strike_counters_are_one_kind`, "a triple strike counter", not read as one kind (widening the guard fails the test). 5 abilities gained. Unread: Spectacular Showdown ("goad each creature that had a double strike counter put on it this way")
