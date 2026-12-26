# [no-opponent-has-more]

**Text:** "Commander creatures you own have "Whenever this creature attacks a player, if no opponent has more life than that player, …"" (Guild Artisan, Agent of the Shadow Thieves, Hardy Outlander, Sword Coast Sailor, Veteran Soldier)

**Tree:** `Not(HasMore { who: AnOpponent, what: Life, than: That })`, rendered "no opponent has more life than that player" (`unparse::not_condition`)

**Status:** settled (b144): [has-more] keeps the quantifier as printed and reads `AnOpponent` as "at least one opponent", so "no opponent has more" is that condition's negation: true when not even one opponent's life total exceeds that player's. The attacked player is one of the opponents, and it never has more life than itself, so it needs no exclusion. No new node. Read only for a `Holding` and a player after "than" (`parse/conditions.rs`); near miss in `round_b144`: "no opponent has more creatures than that player" stays unread. +5 abilities. Siblings not read, another shape: "if a player has more life than each other player" (Ghazbán Ogre, Wild Dogs), "if that player has more cards in hand than each other player" (Battle Angels of Tyr).
