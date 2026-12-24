# [all-creature-types]

**Text:** "becomes a 2/2 creature with all creature types"

**Tree:** `Becomes` and `AlsoIs(EveryCreatureType)`, the same duration

**Status:** settled: the second adds to the types the first sets

---

**Text:** "Equipped creature gets +1/+1 and is all creature types." (Stalactite Dagger, Undercover Skrull), "Up to two target creatures each get +2/+0 and gain all creature types until end of turn." (Blades of Velis Vel, Shields of Velis Vel; Volatile Claws with "Until end of turn" first), "This land becomes a 4/3 creature with vigilance and all creature types until end of turn." (Faceless Haven, Soulstone Sanctuary)

**Tree:** "is all creature types" is `Static::Is { types: EveryCreatureType }`, as "is every creature type" is; the pump is `Modify` then `AlsoIs { types: EveryCreatureType }`, one subject and one duration; the keywords before "and all creature types" are the `Becomes`'s `gains`

**Status:** settled (b120): "all creature types" and "every creature type" are one set, what changeling grants (CR 702.73a, "This object is every creature type"). Named rewrite `syn::every_creature_type`: the renderer says "every creature type" and the round trip accepts "all creature types" in its place. The pump arm needs a duration after the types, or a leading one (`During`); near miss in unit test `all_creature_types_is_every_creature_type`, "Target creature gets +1/+1 and gains all creature types." with no duration is refused (widening the guard fails the test). Unread: "gain all basic land types" (Energybending), "is every creature type" after a counter-bearing subject (Omo, Queen of Vesuva), "has base power and toughness 4/4, gains all creature types, and gains flying" (Wings of Velis Vel, a three-item list)

---

**Text:** "Lands you control gain all basic land types until end of turn." (Energybending)

**Tree:** `Effect::AlsoIs { what, types: EveryBasicLandType, dur: UntilEndOfTurn }`, the effect form of the static "Lands you control are every basic land type in addition to their other types" (Prismatic Omen)

**Status:** settled (b123): "gain" adds the types and the lands keep their other types and subtypes (CR 305.7: "If a land gains one or more land types in addition to its own, it keeps its land types and rules text, and it gains the new land types and mana abilities"; CR 305.6 for the mana abilities). The effect renderer now says the TypeSet it holds; it said "all creature types" for every `Effect::AlsoIs`. The arm is the literal "gain all basic land types", so it has no filter to widen; "gain all land types" is not read (near miss in `round_b123::lands_gain_all_basic_land_types`)
