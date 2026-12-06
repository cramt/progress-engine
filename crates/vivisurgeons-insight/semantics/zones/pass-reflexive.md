# [pass-reflexive]

**Text:** "When ~ enters, for each opponent, tap up to one untapped creature you control. When you do, gain control of target creature that player controls with power less than or equal to the tapped creature's power for as long as you control ~" (Nihiloor)

**Tree:** a lone "When you do" sentence after a loop over players that says "that player" goes into the pass as the sentences are read (sentences.rs, so the pointer tree has it too), and the pass's object is bound there ([dig-per-pass]): `ForEach { With { [Tap(the pass's creature), WhenYouDo(..)] } }`, one creature chosen and one reflexive trigger per opponent, "that player" the pass's opponent. One that says no "that player" stays after the loop

**Status:** settled (b69, the b68 overseer finding): Nihiloor's ruling, "you choose up to one creature for each opponent … a separate triggered ability is put on the stack for each creature you tapped this way". The tree chose one creature outside the loop, tapped it once per opponent and triggered once. The ruling taps them all at once; the passes tap one after another, which no card here tells apart. 1 corpus tree
