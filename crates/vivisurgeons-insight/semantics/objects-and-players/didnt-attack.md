# [didnt-attack]

**Text:** "if this creature didn't attack this turn" (Air Nomad Student, Civilized Scholar), "destroy that creature if it didn't attack this turn" (Aggression), "all untapped creatures that player controls that didn't attack this turn" (Angel's Trumpet, Kratos, God of War)

**Tree:** the condition is `Condition::Not(Attacked { what, this_combat })`, the negation of "if this creature attacked this turn"; the post is `Post::Not(Attacked { this_combat })`, the negation of "each creature that attacked this turn".

**Status:** settled (b142): "attacked" is having been declared as an attacker (CR 508.1a), so "didn't attack" is never having been declared one, in this combat or any combat this turn as the words say. A creature that couldn't attack also didn't attack; Season of the Witch's "except for creatures that couldn't attack" is its own exception, unread. The guard: "didn't attack" then "this turn" or "this combat"; "if this creature didn't attack" with no time stays unread (`round_b142`, widened and seen failing). Unread siblings: Erg Raiders ("unless it came under your control this turn"), Season of the Witch (the exception), Maddening Imp, Nettling Imp, Norritt, Arcum's Whistle, Siren's Call ("the active player has controlled continuously", "Ignore this effect for each creature …"), Oracle en-Vec ("During that player's next turn"). +5 abilities.
