# [cast-this-turn-permanent]

**Text:** "Return this enchantment to its owner's hand: Target creature you cast this turn has base power and toughness 0/1 until your next upkeep." (Cycle of Life)

**Tree:** `Post::CastThisTurn(You)` on any object that is not a spell; `WillCastThisTurn` stays on spells ([next-spell-this-turn]: "the next creature spell you cast this turn", "artifact spells you cast this turn cost {1} less")

**Status:** settled: a creature on the battlefield can't be a spell still to be cast, so "you cast this turn" on it says one already cast; Cycle of Life's ruling: "This does not work on creatures which are put onto the battlefield by an effect instead of by being cast." With `WillCastThisTurn` the ability had no legal target. The renderer says a non-spell's `CastThisTurn` in Oracle's present tense ("creature you cast this turn"), and a spell's as "you've cast". Cycle of Life is the corpus's only non-spell "you cast this turn" at b117
