# [clash]

**Text:** "Clash with an opponent. If you win, return ~ to its owner's hand." (Research the Deep), "clash with defending player" (Marvo, Deep Operative), "If you win, gain control of enchanted creature. Otherwise, that player gains control of enchanted creature." (Captivating Glance)

**Tree:** `Effect::Clash(AnOpponent | DefendingPlayer)`, then `If { order: Leading, cond: WonClash, … }`; "that player" after it is `Player::That`, the opponent clashed with

**Status:** settled (b107): "Clash with an opponent" means "Choose an opponent. You and that opponent each clash" (CR 701.30b); you win if you revealed a card with a higher mana value than every other card revealed in it (CR 701.30d). A bare "if you win," is a clash's: a coin flip always says "the flip" (`WonFlip`), so the condition needs the comma right after "you win". The round trip takes Pollen Lullaby's "the player's next untap step" as "their" (`syn::their`, as `syn::that_player` already takes "the player"). Unread siblings: "you may clash" in a trigger that breaks later, and the clash lines whose other sentences break
