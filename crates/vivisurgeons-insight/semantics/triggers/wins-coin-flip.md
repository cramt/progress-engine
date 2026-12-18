# [wins-coin-flip]

**Text:** "Whenever you win a coin flip, create two Treasure tokens" (Tavern Scoundrel, Setzer, Chance Encounter, Karplusan Minotaur), "Whenever a player wins a coin flip, draw a card" (Zndrsplt, Okaun), "Whenever you lose a coin flip"

**Tree:** `Event::WinsFlip { who, won }`, a player event read beside "you unlock this door"; `won: false` for "lose". The resolution-time "If you win the flip" stays `Condition::WonFlip`.

**Status:** settled (b111): CR 705.2, "If the call matches the result, the player wins the flip. Otherwise, the player loses the flip. Only the player who flips the coin wins or loses the flip"; a flip that cares only about heads or tails is won by no one, so it triggers neither. Unread: Karplusan Minotaur's "this creature deals 1 damage to any target of an opponent's choice" (the lose trigger breaks on the opponent's choice).
