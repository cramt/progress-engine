# [otherwise]

**Text:** "Otherwise, …"

**Tree:** `Otherwise`, the other branch of the "if" before it

**Status:** settled: no option was offered, so it is no "If you don't"

Amended b131: after several `If`s said one after the other, it is the branch where none of them held ([otherwise-after-chained-ifs]).

Amended b133: after an `IfYouDo` ("You may sacrifice two Foods. If you do, … Otherwise, …", Giant Opportunity; Insatiable Appetite, Pippin's Bravery, Charnel Troll, Fraying Line, Mistbreath Elder, Petals of Insight, Rent Is Due, Spitting Slug: the 9 corpus trees with the shape at ca2521d6), an `Otherwise` is the branch where that "if you do" did not hold: the instruction before it was not carried out: an option offered and not taken (Giant Opportunity), or a mandatory instruction that could not be done (Charnel Troll's "exile a creature card from your graveyard" with none there; Mistbreath Elder's "return another creature you control" with none). For the optional ones that is what `IfYouDont` means. The status above is about an "Otherwise" with no option before it, and still holds there. The node stays `Otherwise`, not a second encoding of `IfYouDont`: like a run of `If`s ([otherwise-after-chained-ifs]), the branch it is the other side of is fixed by the tree's order, the branch before it in the same list, so `Otherwise` names "not that branch" for whatever kind of branch precedes it. Rewriting the 9 to `IfYouDont` would need a named rewrite for "Otherwise" → "If you don't" with no gain in meaning. Chancellor lowers an `Otherwise` only after `If`s of one card (lower.rs) and refuses it after an `IfYouDo`.
