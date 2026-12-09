# [each-ability]

**Text:** "~ has each activated ability of the exiled cards used to craft it. You may activate each of those abilities only once each turn." (The Enigma Jewel), "… all activated abilities of all cards you own in exile with cage counters on them. You may activate each of those abilities only once each turn." (Mairsil)

**Tree:** `HasAbilitiesOf` as for "all activated abilities of", then `Static::GrantedAbilitiesLimit(Limit::TimesPerTurn(1))`; "each activated ability of" through one named rewrite (`syn::each_ability`)

**Status:** settled: "has each X ability of" and "has all X abilities of" grant the same set; the limit applies to each granted ability on its own, as "each of those abilities" says
