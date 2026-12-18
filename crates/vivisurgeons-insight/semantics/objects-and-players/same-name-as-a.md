# [same-name-as-a]

**Text:** "Your opponents can't cast spells with the same name as a card exiled with ~" (Godsend, Circu, Dimir Lobotomist; Mindreaver's counter, Circle of Confinement's trigger), "a creature or planeswalker spell with the same name as a card in their graveyard" (Dragonlord Kolaghan), "an instant or sorcery card with the same name as a card in your graveyard" (Frostpyre Arcanist), "spells with the same name as a nontoken permanent" (Cornered Market), "a legendary card with the same name as a legendary permanent you control" (Key to the Side-Door)

**Tree:** `Post::SameNameAs(Objects { quant: One, filter })`, the node a reference reads to ("with the same name as that card"), its object described instead of pointed at

**Status:** settled (b113): the name is any one of the described objects' names, so an object qualifies when some such object shares its name (CR 201.2a: "Two or more objects have the same name if they have at least one name in common"). Only an object said with "a"/"an" is read, never a target (near miss in unit test `same_name_as_a_described_object`: "the same name as target card in a graveyard" is refused, as no target is chosen inside a filter)
