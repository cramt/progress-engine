# [least-of-stat]

**Text:** "destroy the creature with the least power" (Porphyry Nodes), "deals 2 damage to the creature with the least toughness" (Purging Scythe), "sacrifices a creature with the least power among creatures they control" (Witch-king, Bringer of Ruin)

**Tree:** `Post::Least(stat)` and `Post::LeastAmong { stat, among }`, `Quant::One` as [greatest-one]

**Status:** settled: the mirror of `Greatest`/`GreatestAmong`, the smallest value of the stat among creatures on the battlefield or among those named. Kept as their own variants rather than a field on `Greatest`, which would move every Greatest tree; folding the four into one post with a `Greatest`/`Least` end is a representation change for its own commit. "if it has the least power or is tied for least power among …" (Wretched Banquet) is a condition and still unread. b48, 1 ability alone, 4 with [tied-you-choose]
