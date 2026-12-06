# [or-conditions]

**Text:** "if a nonland permanent left the battlefield this turn or a spell was warped this turn"

**Tree:** `Or([DidThisTurn(Leaves), DidThisTurn(CastUsing { "warp" })])`

**Status:** settled: "a spell was warped" is one cast for its warp cost (CR 702.185c); "or" between two whole conditions is either one
