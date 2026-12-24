# [scried-this-turn]

**Text:** "Activate only if you've scried or surveilled this turn" (Proctor of Potential), "If you've scried or surveilled this turn, put a +1/+1 counter on that creature instead" (Desperate Futurescribe), "As long as you've scried or surveilled this turn" (Surveillance Phantasm), "As long as you've surveilled this turn" (Darkblade Agent)

**Tree:** `Condition::DidThisTurn(Performs { who, "scry" | "surveil" })`, or `DidThisTurn(Or([Performs scry, Performs surveil]))` for "scried or surveilled": the past form of [scry-or-surveil]'s trigger event, read in the [faces-dilemma] arm and rendered through `syn::did_this_turn`

**Status:** settled (b121): scry and surveil are keyword actions a player performs (CR 701.22a, 701.25a), so having scried this turn is that event having happened this turn, the same `Performs` the trigger "Whenever you scry or surveil" reads. Only "scried" and "surveilled", and only with "this turn": "As long as you've surveilled, …" is refused (near miss in `round_b121::scried_or_surveilled_this_turn`). Unread: Eye of Duskmantle's "cards in your graveyard you've surveilled this turn" (cards put there by a surveil, an object filter, not this condition).
