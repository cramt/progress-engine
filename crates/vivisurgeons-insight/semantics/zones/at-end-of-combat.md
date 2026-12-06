# [at-end-of-combat]

**Text:** "At end of combat, …" (printed), "destroy that creature at end of combat", "at end of combat, exile it …" (Fortune, Loyal Steed)

**Tree:** `Step::EndOfCombat`: printed `Trigger::At(EndOfCombat(Each))`, in an effect `Delayed { step: EndOfCombat(The) }`; rendered "at the beginning of the end of combat step", taking "at end of combat" through one named rewrite (`syn::at_end_of_combat`)

**Status:** settled: CR 511.2, abilities that trigger "at end of combat" trigger as the end of combat step begins
