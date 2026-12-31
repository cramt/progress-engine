# [restrict-then-base-pt]

**Text:** "Whenever equipped creature attacks, choose up to one target creature. That creature can't be blocked this turn and has base power and toughness 1/1 until end of turn." (Atomic Microsizer)

**Tree:** `[Restrict { what, rule, dur: ThisTurn }, Becomes { what, pt: Some(size), types: [], gains: [], dur: UntilEndOfTurn }]`, both on the same object (`Bound(0)`, the chosen target): the rule keeps its own "this turn" and the size its own duration, as [modify-then-restrict] and Riverfall Mimic's "… 3/3 until end of turn and can't be blocked this turn" ([twice-said-duration]) read the other order. The size-only `Becomes` is the encoding "has base power and toughness" already has ([instead-base-pt]). The renderer says the subject once ("that creature can't be blocked this turn and has base power and toughness 1/1 until end of turn").

**Status:** settled (b155): CR 613.4b, a base size set by an effect applies in layer 7b; the rule is a separate effect with its own duration (CR 611.2a). An unsigned size only: "and has base power and toughness +1/+1" is refused (near miss in `round_b155::restriction_then_base_size_shares_its_subject`). Unread siblings at b155: none in the snapshot's unparsed lines carry "can't … and has base power".
