# [entries-this-turn]

**Text:** "the number of nontoken creatures you had enter the battlefield under your control this turn" (Gyome), "for each land you had enter the battlefield under your control this turn" (Emergent Sequence), "the number of Goblins that entered the battlefield under your control this turn" (Hobgoblin Bandit Lord)

**Tree:** `Amount::EntriesThisTurn { what, under }`, and a `ForEach` over such objects whose clauses don't act on each is `Repeat { times: EntriesThisTurn }`; rendered as the `CountOf`/`ForEach` it was

**Status:** settled: a count of objects that entered this turn counts the entries, including objects since gone, no longer of the type or under another's control (Scryfall rulings on Gyome and Hobgoblin Bandit Lord); the objects acted on ("put a +1/+1 counter on each creature that entered …", Shaile) stay [entered-under]'s permanents now on the battlefield
