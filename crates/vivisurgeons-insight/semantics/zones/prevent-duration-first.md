# [prevent-duration-first]

**Text:** "Prevent all combat damage that would be dealt this turn to Dogs you control" (Pack Leader), "… dealt this turn by creatures your opponents control" (Obscuring Haze, Divine Light, Redeem), "Prevent all damage that would be dealt to you this turn by attacking creatures" (Heavy Fog; Deep Wood, Scarecrow, Al-abara's Carpet, Channel Harm, Eerie Interference, Lithomancer's Focus, Consulate Surveillance, Healing Grace, Shieldmage Advocate: the duration between recipient and source, b110)

**Tree:** named rewrite `syn::prevent_duration_first`: the duration said before the recipient or source, or between the two, is the same `Prevent { dur }` as "dealt to Dogs you control this turn"; the renderer says the duration last and the round trip accepts it first or between

**Status:** settled (b23): a prevention shield is one continuous effect for its duration (CR 615.1) wherever the duration is said
