# [one-or-more-targets]

**Text:** "target spell or ability with one or more targets" (Wyll's Reversal), "Whenever you cast a spell with one or more targets, draw that many cards" (Voracious Bibliophile)

**Tree:** `Post::WithOneOrMoreTargets`, beside `Post::WithSingleTarget`; Bibliophile's "that many" is `Amount::ThatMany`

**Status:** settled: a spell or ability with one or more targets is one that had targets chosen as it was put on the stack, however many (CR 115.1, 601.2c). `ThatMany` after a trigger is the triggering event's quantity, as "that much damage" after "is dealt damage" is (Barbed Servitor); a cast event's quantity, said of a spell "with one or more targets", is how many targets the spell has, the number CR 601.2c fixes as it is cast. Open: `Amount::NumberOfTargets(Bound(that spell))` would say it outright, and would need a named rewrite to round-trip "that many"
