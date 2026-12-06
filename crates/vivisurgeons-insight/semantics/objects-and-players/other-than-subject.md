# [other-than-subject]

**Text:** "Each creature gets +1/+1 for each other creature on the battlefield that shares at least one creature type with it", "Enchanted creature gets +1/+1 for each other creature you control"

**Tree:** the count's "other" is `OtherThan(Itself)`, the creature getting the bonus

**Status:** settled: Coat of Arms' own example gives two Goblin Warriors and a Goblin Shaman +2/+2 each, so a creature never counts itself; "with it" there is the same `Itself`, each in turn ([each-itself]); so is "on it" and "that creature" in the count (Toxrill's "each slime counter on them", Mirror Box's "the same name as that creature"). They were `Bound`. Sliver Legion, Heroes' Podium, Vampirism, Bravado, Stoneforge Masterwork, Thelon, Righteous Authority. "Another" of the subject's kind in a trailing condition is the same: "each creature you control gets +1/+1 … if it has the same name as another creature you control" is `One` with `OtherThan(Itself)` (Liara of the Flaming Fist), and "Enchanted creature has shroud as long as its controller controls another creature" `One` with `OtherThan(ClauseObject)` (Favorable Destiny); `Quant::Another` alone is other than the card itself, which neither creature need be
