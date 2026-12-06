# [that-opponent]

**Text:** "Whenever a player attacks one of your opponents, if that opponent has more life than another of your opponents, …" (Breena, the Demagogue)

**Tree:** `HasMore { who: That, what: Life, than: AnotherOpponentThan(That) }`: `That` is the attacked opponent, as Combat Calligrapher's "attacking that opponent" is, and `AnotherOpponentThan` any one of your other opponents; rendered "that player", taking "that opponent" through one named rewrite (`syn::that_opponent`)

**Status:** settled: the condition holds if some other opponent of yours has less life than the attacked one
