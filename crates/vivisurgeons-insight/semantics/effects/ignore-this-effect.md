# [ignore-this-effect]

**Text:** "Any player may pay {2} for that player to ignore this effect until end of turn" (Leonin Arbiter), "That creature's controller may sacrifice a permanent of their choice for that player to ignore this effect until end of turn" (Volrath's Curse), "Its controller may exile three cards from their graveyard …" (Lost in Thought)

**Tree:** `Static::IgnoreThisEffect { who, cost, dur }` beside the statics it lets that player ignore

**Status:** settled (b74): CR 116.2d, a special action a player takes any time they have priority to ignore the effect of that static ability for a duration; no stack, no trigger, so a static of its own rather than an activated ability. "Any player" is `Player::Each`, said back through `syn::any_player_may`. Read only with "for that player"; Damping Engine still breaks earlier, at its subject
