# [attacks-despite-defender]

**Text:** "can attack as though it didn't have defender", "can attack this turn as though …"

**Tree:** `Restriction::AttacksDespiteDefender`, the effect's duration `ThisTurn`

**Status:** settled: a permission said as a rule of the object, as "can block an additional creature" is

---

**Text:** "Creatures you control can attack as though they didn't have defender." (High Alert, Ghalta the Immovable), "{1}{W}: Creatures you control with defender can attack this turn as though they didn't have defender." (Wakestone Gargoyle)

**Tree:** the same `Restriction::AttacksDespiteDefender` on the plural subject: "they" is the plural of the same pronoun, read in both the static and the effect arm; the renderer's `syn::it` already says either

**Status:** settled (b103): the pronoun agrees with its subject and names nothing else (each of the creatures, as the singular names the one). Only "it" and "they" (unit test `they_can_attack_as_though_they_didnt_have_defender`, near miss "as though we didn't"). 6 abilities on 6 cards (Felothar the Steadfast, Ghalta the Immovable, Guardians of Oboro, High Alert, Rolling Stones, Wakestone Gargoyle). Siblings (grep of the unparsed lines for "didn't have defender"): the singular lines left break elsewhere (Backstreet Bruiser's "counters among creatures", Demon Wall's "has a counter on it", Mobile Fort, Walking Wall, Wall of Wonder, Nivix Cyclops and Territorial Witchstalker's "gets … and can attack this turn as though", Colossus of Akros's "has trample and can attack", Prison Barricade, Surveillance Phantasm, The Pride of Hull Clade, Walking Bulwark, Weathered Sentinels): unread.
