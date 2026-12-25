# [colors-among]

**Text:** "Vivid — This spell costs {1} less to cast for each color among permanents you control" (Wildvine Pummeler, Rime Chill), "Activate only if there are five colors among permanents you control" (Puca's Eye), "To solve — There are five colors among permanents you control" (Case of the Shattered Pact)

**Tree:** `Amount::NumberOfColors(ColorsOf(<objects>))`, the node "the number of colors among permanents you control" and "for each color among" already read: in `Static::CostChangePer`'s `per`, and in `Condition::AmountIs { n, op: Eq, value: N(<n>) }` for "there are <n> colors among"

**Status:** settled: the colors the objects have between them, each counted once (CR 105.1, "There are five colors in the Magic game: white, blue, black, red, and green"), so "there are five colors" is all five, and `Eq` says it as printed; it can't be more. One node for one count, the one the parsed Vivid abilities already use. 4 corpus abilities (b134). Unread: Happily Ever After (breaks at "and/or" in its next condition), "protection from each color among permanents you control" (2 lines), "the most common color among all permanents" (7 lines), First Family's "colors among permanents you control and spells you've cast this turn"
