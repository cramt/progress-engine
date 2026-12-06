# [except-for]

**Text:** "Then destroy all creatures except creatures chosen this way" (Unstable Glyphbridge), "Destroy all creatures and planeswalkers except for commanders" (Slash the Ranks)

**Tree:** `Post::Except(filter)` on the objects: none of what the filter describes; rendered "except for X", and the round trip takes "except X" through one named rewrite (`syn::except_for`)

**Status:** settled: one exclusion with or without "for". Refused before "and" ("except for lands and tokens" would split the list) and for abilities ("lands … except mana abilities" excepts the abilities, not the lands)
