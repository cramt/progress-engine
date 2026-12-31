# [cant-cast-unless]

**Text:** "Threshold — You can't cast this spell unless there are seven or more cards in your graveyard." (Proft, Sinister Mastermind), "You can't cast ~ unless an opponent lost life this turn." (Rakdos, Lord of Riots)

**Tree:** `Static::CastOnly([Limit::OnlyIf(c)])`, the same tree as "Cast this spell only if c" ([cast-only]). Named rewrite [cant-cast-unless]: the round trip accepts "you can't cast this spell unless c" (or the card's name, or "this [descriptor]") for "cast this spell only if c". The spell itself only: "you can't cast creature spells unless …" restricts other spells and is not read here

**Status:** settled (b153): CR 601.3, a player can begin to cast a spell only if a rule or effect allows it and no rule or effect prohibits it; "you can't cast this spell unless c" prohibits the cast while c is false, which is "only if c", and "unless" is "if not"
