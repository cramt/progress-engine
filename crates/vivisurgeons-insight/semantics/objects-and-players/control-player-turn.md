# [control-player-turn]

**Text:** "You control target player during that player's next turn" (Mindslaver, Sorin Markov, Worst Fears), "you control target opponent during their next turn" (Construct a Cosmic Cube, The Dominion Bracelet), "you gain control of target opponent during that player's next turn" (Emrakul, the Promised End)

**Tree:** `Effect::ControlPlayerNextTurn(who)`, rendered "you gain control of … during that player's next turn"; the round trip takes "control" and "during their next turn" through two named rewrites (`syn::control_player_turn`, `syn::that_players_or_their`)

**Status:** settled (b37): CR 724.1, "Some cards allow a player to control another player during that player’s next turn", and both wordings name the same control for the controlled player's next turn; "their" after one target player is that player. 5 corpus abilities newly parsed
