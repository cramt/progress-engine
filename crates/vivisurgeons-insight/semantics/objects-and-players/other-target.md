# [other-target]

**Text:** "up to one other target creature or spell"

**Tree:** `Quant::OtherTarget`: "other" holds of every kind the filter lists

**Status:** settled: said once before "target", it qualifies the whole noun phrase

---

**Text:** "Target creature gets +2/+0 and gains first strike until end of turn. Up to one other target creature gets +0/+2 …" (Rally Maneuver), "Target creature you control deals damage equal to its power to each of two other target creatures" (Betrayal at the Vault), "Destroy target artifact or enchantment and up to one other target artifact or enchantment" (Relic Crush); against "When ~ enters, put a +1/+1 counter on each of up to two other target creatures" (Alharu), "Whenever ~ attacks, attach up to one target Equipment to her. Then up to one other target attacking creature gets +X/+0 …" (Amy Rose)

**Tree:** `OtherTarget { n, up_to, than }`: `than: EarlierTargets` when the ability chose a target before it that could be one of these (a card type in common, or either side names none), else `than: Source`

**Status:** settled (b97): CR 115.3 lets one object be chosen once for each "target" in an ability; "other" takes that away, so the object can't be any earlier target that could also be one of these. The rulings say so: Rally Maneuver "You cannot target the same creature twice", Arm the Cathars "all three targets must be different creatures", Blue Dragon "cannot target the same creature multiple times" (and its last two targets "can be any creature", so the Dragon itself is not excluded). With no such target before it, "other" means other than the object the ability is of (except a graveyard target after a death the trigger names, which is other than the dead object's card: [other-target-than-the-dead], Colfenor): Alharu's enters trigger, and Amy Rose and Rhino, Terrible Trampler, whose earlier targets (an Equipment; an artifact or land) can't be the creatures that follow (the type test reads Equipment and Vehicle as artifacts, Auras and Sagas as enchantments, creature and land subtypes as their types). Settled per ability after it is read (`lib.rs`'s `other_targets`); a quoted ability is its own scope. Open: an artifact target before creatures (Rhino) could be an artifact creature; the reading takes "other" against the source there, as the printed types differ. `AnyOtherTarget` is read the same way ([any-other-target], b98); `AnyNumberOfOtherTarget` is unchanged.

---

**Text:** "another target creature", "another target permanent you control"

**Tree:** `OtherTarget { n: N(1), up_to: false, than }`, rendered "another target"

**Status:** settled (b100): "another target" is one other target, the same quant as "up to one other target" without the up-to; it had its own unit quant, which no `than` could be set on. Folded as a representation change (360 corpus trees, proved by a sed of the old snapshot); no tree said "one other target", so the rendering is unambiguous

---

**Text:** "Target creature fights another target creature" (Blood Feud, Pit Fight), "Target creature gets +2/+2 until end of turn. Another target creature gets -2/-2" (Consume Strength), "Target artifact or creature becomes a copy of another target artifact or creature" (True Polymorph), "If this spell was kicked, destroy another target land" (Dwarven Landslide)

**Tree:** `OtherTarget { n: N(1), up_to: false, than: EarlierTargets }` when an earlier target of the ability (or mode) could be the same object, by the second entry's type test; else `than: Source`

**Status:** settled (b100): "another target" is read as the second entry reads "up to one other target": CR 115.3 lets one object fill two "target" words, and "another" takes that away. 38 corpus trees moved to `EarlierTargets` (Blood Feud, Breaking of the Fellowship, Clash of Titans, Combine Guildmage, Consume Strength, Cosmic Hunger, Deadshot, Dissension in the Ranks, Domri Rade, Drooling Groodion, Dwarven Landslide, Falling Timber, Fall of the Hammer, Fate Transfer, Garruk Savage Herald, Hidden Strings, Hulk's Thunderclap, Itzquinth, Jilt, Leeching Bite, Markov Retribution, Mutiny, Nexus Mentality, Pit Fight, Ral Zarek, Rites of Reaping, Rookie Mistake, Rushing River, Saheeli Sublime Artificer, Schismotivate, Steal Strength, The Curse of Fenric, Toils of Night and Day, True Polymorph, Ulvenwald Tracker, Urborg Repossession, Wayta, Withdraw); each reads "other than the first target". Near miss: "Destroy target land. Put a +1/+1 counter on another target creature" keeps `Source`. Rhino's open question (an artifact creature filling an "artifact" and a "creature" target) applies here too
