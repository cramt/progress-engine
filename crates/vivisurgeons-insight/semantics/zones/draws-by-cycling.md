# [draws-by-cycling]

**Text:** "If a cycling ability of another nonland card would cause you to draw a card, instead exile cards from the top of your library until you exile a card that shares a card type with the cycled card. You may cast that card …. Then put the exiled cards that weren't cast this way on the bottom …" (Unpredictable Cyclone)

**Tree:** `Static::Replacement { event: DrawsByCycling { who, of }, instead }`; "the cycled card" is `Bound` + `Marked(Cycled)`, the event's card as a replacement's "it" is; when the replacing effects begin with a dig (`UntilFound`), the sentences after it are part of them

**Status:** settled: CR 702.29a, cycling's draw is the ability's effect, and CR 614.1a: the whole "instead" text replaces that draw
