# [those-spells-cast]

**Text:** "If a spell cast this way would be put into your graveyard, exile it instead. If X is 10 or more, copy each of those spells twice." (Finale of Promise)

**Tree:** `Objects { quant: Each, filter: Spell + Marked(Cast) }`, the node "each spell cast this way" reads to; rendered "each spell cast this way", taking "each of those spells" through one named rewrite (`syn::those_spells_cast`)

**Status:** settled (b113): the spells are the ones the ability cast (its ruling: "you copy each of those twice"), not the single "a spell cast this way" of the replacement before, which a reference back would bind. Read only when "cast this way" was said earlier in the ability (near miss in unit test `cast_either_target`: "Copy each of those spells" after a plain cast stays a reference back). "Those spells" is the spell copied and its copies only when "copy" was said in an earlier sentence (Spinerock Tyrant); in the copy's own sentence it is the earlier noun. There it binds both: `Bounds([<the copied spell>, <the copy>])`, the spell the copy's "it" names and the copy the `Copy` made (b114, the b113 review's Spinerock Tyrant finding: the resolver's copy pool took the copy alone, so the original dealt ordinary damage). Only when the pool holds one copy and the ability names what it copied.
