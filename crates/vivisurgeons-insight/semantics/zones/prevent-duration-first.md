# [prevent-duration-first]

**Text:** "Prevent all combat damage that would be dealt this turn to Dogs you control" (Pack Leader), "… dealt this turn by creatures your opponents control" (Obscuring Haze, Divine Light, Redeem)

**Tree:** named rewrite `syn::prevent_duration_first`: the duration said before the recipient or source is the same `Prevent { dur }` as "dealt to Dogs you control this turn"; the renderer says the duration last and the round trip accepts it first

**Status:** settled (b23): a prevention shield is one continuous effect for its duration (CR 615.1) wherever the duration is said
