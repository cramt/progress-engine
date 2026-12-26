# [did-last-turn]

**Text:** "if an opponent lost life last turn" (Feast on the Fallen), "if you lost life last turn" (First Response, Paladin of Atonement), "if an opponent was dealt noncombat damage last turn" (Command the Stage)

**Tree:** `Condition::DidLastTurn(Box<Event>)` over the event `DidThisTurn` would hold (`LosesLife(AnOpponent)`, `PlayerDealtDamage { who, damage }`), rendered back in the simple past with "last turn". Built only for gained life, lost life and dealt damage, the events whose past the renderer says; any other is refused.

**Status:** settled (b145): the event happened at some point during the previous turn, whoever's turn it was. Feast on the Fallen's and First Response's rulings: it "looks at the entire previous turn", "doesn't matter whether [it] was on the battlefield when you lost life", and "checks only if you lost life during the turn, not whether your life total decreased". Not `NoSpellsCastLastTurn`/`TwoSpellsCastByAPlayerLastTurn` (the werewolf conditions, kept as they are). Unread: Ephara, God of the Polis ("if you had another creature enter the battlefield under your control last turn"), "during their last turn" (Arboria, Avenge, O-Kagachi, Weathered Sentinels: the player's own previous turn, not the previous turn), Invasion of Fiora ("since your last turn").
