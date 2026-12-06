# [if-cant]

**Text:** "At the beginning of your upkeep, sacrifice a creature. If you can't, sacrifice this artifact." (Eldrazi Monument), "Target player reveals their hand. That player discards a card with that name. If they can't, you draw a card." (Brain Pry), "If that player can't, they discard a card, …" (Doom Foretold)

**Tree:** `If { order: Leading, cond: Condition::Cant(who), then }` after the instruction, its sibling

**Status:** settled (b49): CR 101.3, the impossible part of an instruction is ignored and the card says what happens instead; the condition holds when `who` could not do what the instruction before asked. Only a bare "can't" before the comma: "if you can't cast spells" is no failed instruction. "If you don't" after a `may` stays `IfYouDont` (a declined option, not an impossible one)
