# [countered-this-way]

**Text:** "Counter all other spells. Draw a card for each spell countered this way." (Swift Silence), "you may copy the spell countered this way" (Psychic Rebuttal), "for each spell and ability countered this way" (Glen Elendra's Answer)

**Tree:** `Post::Marked(Marked::Countered)`, as "cards drawn this way" is `Marked(Drawn)`; the resolver matches the mark to the effect's `Counter` alone (not `PutCounters` or `RemoveCounters`). Psychic Rebuttal's line binds its spell as `LinkedBound { line: 0, binder: 0 }`, the first line's target.

**Status:** settled (b159): the spells and abilities the counter before countered (CR 701.6a: countered, it doesn't resolve and leaves the stack). Only with "this way" after the noun, as every `marked_this_way` mark: "for each countered spell" stays unread. That test records the behaviour and guards nothing, since it stays unread with "countered" in `marked` too; no near miss that parses was found. Swift Silence's "Draw a card for each" is a `ForEach` over one `Draw`, as Decree of Pain's and Reprocess's are. Still unread beside it: "If a permanent's ability is countered this way" (Green Slime, Teferi's Response, Trickbind) and Tishana's Tidebinder's "If an ability of an artifact, creature, or planeswalker is countered this way", a condition on the countered ability's source.
