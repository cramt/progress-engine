# [the-difference]

**Text:** "if you have fewer than seven cards in hand, draw cards equal to the difference", "If that player has more cards in hand than you, draw cards equal to the difference", "if the amount of mana spent to cast it was less than its mana value, target opponent loses life equal to the difference"

**Tree:** `Condition::PlayerHas { who, op: Op::Lt, n, what }`; `Amount::TheDifference`

**Status:** settled: the difference is how far apart the two sides of the comparison the condition before it tested are, which the condition holds, so the amount names no side again; strictly "fewer than seven" is kept apart from "six or fewer" because the difference is counted from the number said (Kozilek, the Great Distortion, Damia, Krang, The Ten Rings, Balance of Power, Ancient Cellarspawn; 11 corpus abilities). "The difference between those results" names its two sides and is not this
