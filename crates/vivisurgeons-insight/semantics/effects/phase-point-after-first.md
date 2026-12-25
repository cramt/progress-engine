# [phase-point-after-first]

**Text:** "If it's your main phase, there is an additional combat phase after this phase, followed by an additional main phase." (Overpowering Attack); "… there is an additional combat phase after this phase followed by an additional main phase." (All-Out Assault)

**Tree:** `AdditionalPhases { after, phases: [Combat, Main] }`, the same list as "After this phase, there is an additional combat phase followed by an additional main phase"; the unparse accepts the point said after the first phase, with or without the comma, through the named rewrite `syn::phase_point_after_first`

**Status:** settled (b131): the phases are added directly after this phase (CR 500.8), one "followed by" the next, and where "after this phase" is said changes nothing. Only after a single added phase, and only "followed by" another added phase (near miss in `phase_point_said_after_the_first_phase`: "followed by your end step" stays unparsed). 2 corpus abilities gained (All-Out Assault with [next-attack], Overpowering Attack). Unread: World at War ("After the second main phase this turn"), Great Train Heist ("If it's your combat phase"), Bumi ("Only land creatures can attack during that combat phase"), which break elsewhere.
