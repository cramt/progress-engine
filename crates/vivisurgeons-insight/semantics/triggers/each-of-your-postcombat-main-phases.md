# [each-of-your-postcombat-main-phases]

**Text:** "At the beginning of each of your postcombat main phases, …" (Tymna the Weaver, Kirri, Sorin of House Markov)

**Tree:** `Step::PostcombatMain(Whose::Yours)`, the step "your postcombat main phase" names

**Status:** settled (b98): CR 505.1a, "Only the first main phase of the turn is a precombat main phase. All other main phases are postcombat main phases", including those an additional combat phase brings. A step trigger triggers at the beginning of each such phase, so "each of your postcombat main phases" and "your postcombat main phase" are one step, as [step-on-whose-turn]'s `syn::your_main_phase` reads "each of your main phases". Named rewrite `syn::your_postcombat_main_phase`. Unread siblings, breaking after the step: Neheb ("add {R} for each 1 life your opponents have lost"), the Raid card ("Until end of combat on your next turn"), "there is an additional beginning phase after this phase"; "each of enchanted player's postcombat main phases" and "each of that player's …" (breaks at "player"), "each of your upkeeps" (breaks at "upkeeps").
