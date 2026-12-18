# [has-more]

**Text:** "if an opponent has more life than you" (Linvala, the Preserver), "if you have more life than an opponent" (Glorious Enforcer, Survival Cache, Feudkiller's Verdict), "if you have more cards in hand than each opponent" (Akuta, Born of Ash, Death of a Thousand Stings, Exile into Darkness, Kitsune Bonesetter, Descendant of Kiyomaro, Okina Nightwatch, Secretkeeper)

**Tree:** `Condition::HasMore { who, what: Holding, than: Player }`

**Status:** settled (b109): one player's count compared with another's, true when it is greater. The quantifier on `than` is kept as printed and means what it says: "than an opponent" (`AnOpponent`) is more than at least one opponent, "than each opponent" (`EachOpponent`) is more than every opponent, so in a game of three Akuta needs more cards than both. "You have" is the same condition with the second-person verb (the renderer already picked "have" by `player_num`). Near miss in `you_have_more_than_an_opponent_or_each_opponent`: "if you have more cards in hand" with no "than" is not read.
