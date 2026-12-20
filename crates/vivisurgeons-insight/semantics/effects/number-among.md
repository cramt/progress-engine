# [number-among]

**Text:** "Choose 1, 2, or 3 at random. Its controller mills that many cards" (Tibalt's Trickery), "As ~ enters, choose 2, 3, or 4 at random." (Haktos the Unscarred)

**Tree:** `Choose(NumberAmong([1, 2, 3], AtRandom))`; the "that many" after it is `ThatMany`, the number chosen, as after [pay-any-energy]'s payment

**Status:** settled: one of the numbers listed, picked by chance and by no player when "at random" follows, as [at-random] reads a player's pick (`PlayerPick`). The list ends the clause, so "choose two abilities from among" is not one. An open "choose a number" stays `Choice::Number`; "choose a number between 0 and 10" (Expel the Interlopers) is a range, unread
