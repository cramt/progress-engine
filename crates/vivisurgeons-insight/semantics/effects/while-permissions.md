# [while-permissions]

**Text:** "While an opponent is searching their library, they exile each card they find. You may play those cards for as long as they remain exiled, and you may spend mana as though it were mana of any color to cast them."

**Tree:** `Static::While { cond, then }`: `then` is done while the condition holds, each effect lasting as long as it says

**Status:** settled: Opposition Agent's ruling, "the last ability … is trying to exile the card and give permission to play it": the permission is given as the card is exiled, with its own duration ("for as long as they remain exiled"), and the spending rule is given with it for casting those cards. The `While` bounds when they are given, not how long they last. The spend permission's `dur` is the play permission's, `ForAsLongAs(In { those cards, Exile })` ([spend-lasts-with-play])
