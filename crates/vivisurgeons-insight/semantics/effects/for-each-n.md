# [for-each-n]

**Text:** "Remove all +1/+1 counters from this creature: For each five counters removed this way, take an extra turn after this one." (Sage of Hours)

**Tree:** `Repeat { times: Every { n, of }, then }`: the clauses once per whole group of `n`, the count `of` divided by `n` and rounded down, as "for every seven cards in your graveyard" already counts (`Amount::Every`)

**Status:** settled (b109): "for each five counters" groups the counters in fives (the card's ruling: "if you remove twelve counters to activate the ability, you'll take two extra turns. If you remove three counters, you won't take any extra turns"). A `ForEach` whose `each` was `N(5)` (the tree the remove-all cost first exposed) looped over five counters once each, which says nothing about groups. Only a leading "for each <number of two or more> <plural objects>,"; "for each counter" is once per counter (near miss in `removing_all_counters_of_a_kind_is_a_cost`). Corpus: Sage of Hours is the only "for each <number>" line, parsed or not.
