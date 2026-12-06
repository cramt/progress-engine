# [chosen-counter]

**Text:** "Choose a counter on target permanent or suspended card. Remove that counter from that permanent or card or put another of those counters on it." (Clockspinning), "choose a counter on target permanent. Put an additional counter of that kind on that permanent." (Ichormoon Gauntlet), "For each non-Saga permanent, choose a counter on it. You may put …" (The Caves of Androzani)

**Tree:** `Choose(CounterOn(objects))`, then `RemoveCounters`/`PutCounters { n: 1, kind: CounterKind::Chosen }`; rendered "a counter of that kind", taking "that counter" (remove) and "another of those counters", "another counter of that kind", "an additional counter of that kind" (put) through one named rewrite (`syn::chosen_counter`); after a `ForEach` whose last step chooses the counter, the sentences that follow go inside the loop (`ast::counter_chosen_in_loop`)

**Status:** settled: Clockspinning's rulings: any kind of counter, chosen on resolution; counters of one kind are alike, so removing "that counter" is removing one of its kind. "Another" and "an additional" add one more of the kind the object already has
