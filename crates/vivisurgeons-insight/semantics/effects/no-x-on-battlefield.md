# [no-x-on-battlefield]

**Text:** "if no creatures are on the battlefield" (Pestilence, Pyrohemia, Withering Wisps, Call to the Grave), "When no creatures are on the battlefield" (Last Laugh), "Cast this spell only if no permanents named ~ are on the battlefield" (Tidal Influence)

**Tree:** `AmountIs { CountOf(Plural <filter> In(Battlefield)), Eq, 0 }`, the tree of "there are no creatures on the battlefield"

**Status:** settled (b74): the same count at zero. Named rewrite `syn::no_x_on_battlefield`. Refused when the filter already names a zone (near-miss test)
