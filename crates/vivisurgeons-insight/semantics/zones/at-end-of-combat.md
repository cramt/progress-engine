# [at-end-of-combat]

**Text:** "At end of combat, …" (printed), "destroy that creature at end of combat", "at end of combat, exile it …" (Fortune, Loyal Steed)

**Tree:** `Step::EndOfCombat`: printed `Trigger::At(EndOfCombat(Each))`, in an effect `Delayed { step: EndOfCombat(The) }`; rendered "at the beginning of the end of combat step", taking "at end of combat" through one named rewrite (`syn::at_end_of_combat`)

**Status:** settled: CR 511.2, abilities that trigger "at end of combat" trigger as the end of combat step begins

---

**Text (b140):** "Raid — At end of combat on your turn, if you attacked this turn, create a Treasure token" (Lara Croft, Tomb Raider), "At the end of combat on your turn, …" (Sidequest: Play Blitzball)

**Tree:** `Trigger::At(EndOfCombat(Yours))`, rendered "at the beginning of your end of combat step", taking both printed forms through one named rewrite (`syn::at_end_of_combat_on_your_turn`)

**Status:** settled (b140): CR 511.2, as above, of your turns only, as "at the beginning of combat on your turn" is `Combat(Yours)`. The arm runs before the bare "at end of combat" one, which `alt!` would otherwise take and then break at "on". The guard: "at", optional "the", then "end of combat on your turn"; "At the end of combat," alone stays unread (near miss in `round_nine_b::end_of_combat_on_your_turn_is_your_end_of_combat_step`, which fails when "on your turn" is optional). Unread: Rose, Cutthroat Raider ("for each opponent you attacked", breaks at its end); Sidequest: Play Blitzball (breaks at "a player was dealt 6 or more combat damage this turn"). "At the beginning of combat on each player's turn" (Kitt Kanto, Peace in Our Time) is not read: with the step read as `Combat(Each)` both lines parsed wrong, Peace in Our Time's "If they do, they can't attack this turn" as a restriction of the drawn card and Kitt Kanto's "Goad that creature" outside its `WhenYouDo`.
