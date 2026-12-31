# [one-or-more]

**Text:** "one or more" ("one or more creatures you control deal combat damage", "to one or more players", "one or more of your opponents")

**Tree:** `AtLeast(N(1))`, whatever it counts: objects, players or opponents. "one or more of your opponents" as a recipient renders back through `syn::one_or_more_opponents`, which says "of your" or not. There is no second quant for it: b145 and b150 read players and opponents as `Quant::OneOrMore` (7 trees: Contaminant Grafter, Forth Eorlingas!, Hordewing Skaab, Jolene, the Plunder Queen, Molten Lavamancer, Ria Ivor, Bane of Bladehold, The Destined Thief) beside some 430 `AtLeast(N(1))`; b151 moved those 7 and removed `Quant::OneOrMore`.

**Status:** settled (b151): "one or more" is "at least one", as "N or more" is `AtLeast(N)`; the words name no other count, so a second quant for N = 1 only doubled the meaning.
