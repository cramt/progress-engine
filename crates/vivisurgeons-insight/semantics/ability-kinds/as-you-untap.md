# [as-you-untap]

**Text:** "During your next untap step, as you untap your permanents, return this land to its owner's hand" (Undiscovered Paradise)

**Tree:** `Effect::AsYouUntap { whose, then }`, set up when the ability resolves

**Status:** settled (b77): not a delayed trigger (`Delayed { step: Untap }`): CR 502.3 untaps the active player's permanents as a turn-based action that doesn't use the stack, CR 502.4 gives no player priority in the untap step, and the card's rulings say it returns "even if some effect prevents you from untapping it" and "is not replacing the untapping of the land in any way", only "if it is still on the battlefield at the beginning of its controller's next untap". Read only for the untap step (near-miss test); the only corpus card
