# [flip-each]

**Text:** "For each blocking creature, flip a coin. If you win the flip, prevent all combat damage that would be dealt by that creature this turn" (Fighting Chance)

**Tree:** the `If { cond: WonFlip }` sentence goes inside the `ForEach` whose body is the lone `FlipCoin`, and "that creature" is the loop's object

**Status:** settled (b56): each flip decides for the creature it was flipped for; outside the loop the condition asks about one flip of many and "that creature" is every blocker. Only a won/lost flip joins: "If you control a Wizard, draw a card" after it stays the spell's
