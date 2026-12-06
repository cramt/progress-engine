# [played-a-land-this-turn]

**Text:** "If you played a land this turn, add {B} instead"

**Tree:** `Condition::DidThisTurn(Event::PlaysLand { who: You, what: a land })`, `what` the `One` land object of `ast::a_land()`

**Status:** settled: the past of the "you play a land" trigger event, as "you gained life this turn" is of `GainsLife` (River of Tears; 1 corpus ability). Its shape is [plays-land]'s since b58 (f4ad00a1)
