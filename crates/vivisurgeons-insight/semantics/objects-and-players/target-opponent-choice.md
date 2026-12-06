# [target-opponent-choice]

**Text:** "choose target opponent", "choose an opponent"

**Tree:** `Choice::TargetOpponent` and `Choice::Opponent`, apart

**Status:** settled: only the first targets (CR 115), so only it can fizzle or be stopped by hexproof; earlier trees read both as the second. A target player said once before several zones ("Search target opponent's graveyard, hand, and library", Memoricide) is targeted once: the first zone holds `Target`/`TargetOpponent` and the rest `That` (b54; 12 trees, three targets before, which could have been three opponents). The objects of a leading "for each" said once and split between a loop and a counted clause ("For each artifact or creature card in target opponent's graveyard, add {C} and you gain 1 life", Spoils of Evil) hold the target in the first clause and `That` in the rest (`ast::targeted_again`, b84; 1 tree)
