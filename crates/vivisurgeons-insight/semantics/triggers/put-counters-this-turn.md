# [put-counters-this-turn]

**Text:** "As long as you've put one or more +1/+1 counters on ~ this turn, he has flying." (Beast, Erudite Aerialist), "As long as you've put one or more +1/+1 counters on a creature this turn, this creature has trample and lifelink." (Sigardian Paladin), "if you put a counter on a creature this turn"

**Tree:** `DidThisTurn(CountersPut { by: Some(Player(You)), counters, on })`, the event a "Whenever you put one or more counters on …" trigger reads, looked back on over the turn. "you put", "you have put" and "you've put" say it (`syn::did_this_turn`, as [sacrificed-this-turn] and [scried-this-turn] say theirs).

**Status:** settled (b146): "put" is its own past tense, and the perfect "you've put … this turn" is the same look back as the simple past, as [sacrificed-this-turn] reads "you've sacrificed" and [scried-this-turn] "you've surveilled". Only with "this turn" (near miss in unit test `youve_put_counters_this_turn_is_the_put_event_this_turn`). Unread: the relative clause "that you've put one or more +1/+1 counters on this turn" (Kid Loki, La Forge, Thoughtful as Ever) and the count "for each +1/+1 counter you've put on creatures under your control this turn" (Iridescent Hornbeetle) need a post or an amount that holds the counters.
