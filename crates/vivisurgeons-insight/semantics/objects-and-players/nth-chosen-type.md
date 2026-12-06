# [nth-chosen-type]

**Text:** "Enchanted land is the chosen type" (Phantasmal Terrain), "Creatures you control are the chosen type" (Conspiracy), "Each land you control becomes that type until end of turn" (Elsewhere Flask), "Choose a land type and a basic land type. Each land of the first chosen type becomes the second chosen type until end of turn" (Vision Charm), "choose two basic land types" … "Basic lands of the first chosen type are the second chosen type" (Illusionary Terrain)

**Tree:** the static `Is { types: Chosen }` (no "in addition": replacing); `Becomes { types: [ChosenType(None)] }`; "choose a land type and a basic land type" / "choose two basic land types" `Choice::Two(a, b)`, and "the first/second chosen type" `Post::OfNthChosenType`, `TypeSet::NthChosen`, `Adj::ChosenType(Some(_))` naming `a` or `b`

**Status:** settled (b78): setting a subtype replaces the subtypes of its set and keeps card types and supertypes (CR 205.1a, 305.7; Elsewhere Flask's ruling), so `Keeps` counts `ChosenType` as a subtype, as [type-of-choice]'s. The two choices are made in order and the ordinal names one (Vision Charm's ruling: every land changed gets the same type). "two" only before a type choice's plural; "a <type> and a <type>" only between the three type choices
