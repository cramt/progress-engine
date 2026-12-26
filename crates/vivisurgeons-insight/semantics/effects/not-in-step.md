# [not-in-step]

**Text:** "Return target creature card from your graveyard to the battlefield. Then if it isn't your main phase, blight 2" (Dose of Dawnglow)

**Tree:** `Not(InStep(<step>))`, "it isn't" or "it's not" before any step `step()` reads; rendered either way through `syn::its_not`.

**Status:** settled (b140): the negation of "it's your main phase" (`InStep(Main(Yours))`, CR 505.1: a main phase of your turn, precombat or postcombat), so true in any other step or phase and on any other player's turn. A turn is not a step: "it's not your turn" stays `NotYourTurn` (`round_nine_b::it_isnt_your_main_phase_is_not_in_that_phase` asserts the line parses as `NotYourTurn` with no `InStep`; a boundary check, since `step()` reads no "turn", rather than a guard a widening would break). "It isn't your turn" reads as nothing yet (b141). The only such line in the corpus. +1 ability.
