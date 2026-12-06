# [targets-only]

**Text:** "Whenever you cast an instant or sorcery spell that targets only a single creature you control, copy that spell", "a spell that targets only this creature", "Whenever you cast a spell that targets only a single creature, gain control of that creature"

**Tree:** `Post::TargetsOnly(Objects)`: `One` with the filter after "a single", or the card or a reference; "that creature" after it is that targeted object

**Status:** settled: every target the spell has is that one object, chosen once or more (Leyline of Resonance's ruling: the copy has "the same targets (all the same creature you control)"). A spell whose words give it no type is "that spell", so a reference said with a type ("that creature", "that artifact or creature") skips it for the object said as that type that is not itself a spell (Loki, God of Lies; Vesuvan Duplimancy copies the artifact or creature, not the spell); "If you cast a spell this way, that artifact enters tapped" (Edgar) keeps the spell cast, the other candidate being a spell. The same moved Storm, Windrider's "those creatures gain flying" from the spell to the creatures it targets (b43, 8 new trees, 1 corrected)
