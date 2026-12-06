# [may-if]

**Text:** "You may cast it without paying its mana cost if that spell's mana value is 8 or less. If you don't, put that card into your hand", "You may cast that card … if the spell's mana value is less than or equal to …. Otherwise, put it into your hand"

**Tree:** `If { cond, [May { who, … }] }`, the "if" around the "may"

**Status:** settled: the option is offered only if the condition holds, so "If you don't" answers the choice where there was one and the condition where there was not, and "Otherwise" is the other branch of the condition (Breaching Dragonstorm, Bre of Clan Stoutarm; Tainted Pact's "unless it has the same name"; Windbrisk Heights, Mosswort Bridge, Shelldock Isle, Spinerock Knoll's "You may play the exiled card … if …"). It read `May { [If { cond, … }] }`, a choice always offered that did nothing when the condition failed. Selvala's "its controller", said before its condition, stays the entering creature's: a quantified noun in a condition ("each other creature's power") is no referent, as an indefinite is not ([indefinite-in-condition])
