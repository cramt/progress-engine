# [has-initiative]

**Text:** "At the beginning of your end step, if you have the initiative, …" (Feywild Caretaker, Passageway Seer, Imoen, Safana), "Whenever ~ attacks, if you have the initiative, …" (Rasaad yn Bashir), "If you have the initiative, add {C}{C} instead." (Sarevok's Tome)

**Tree:** `Condition::HasInitiative(Player)`, beside `IsMonarch(Player)`

**Status:** settled (b109): "A player who currently has the initiative designation is said to have the initiative" (CR 726.1), a state of the player as being the monarch is (CR 725.1). Taking it is the existing `Effect::Designation`; this is only the test. Near miss in `a_player_has_the_initiative`: "if you take the initiative" is not read as it. A fold of the two designations into one condition was not made: `IsMonarch` has 30 trees and `NoMonarch` beside it, and no card asks "there is no initiative".
