# [pay-repeatedly]

**Text:** "you may pay {2}{B} any number of times" (Tainted Adversary), "you may pay {G} up to three times" (Tranquil Frillback, Hawkeye, Master Marksman), "As an additional cost to cast this spell, you may pay {1}{G} any number of times" (Taste of Paradise)

**Tree:** the payment `Cost::Repeatedly { cost, max }`: the list `cost` paid as many times as the payer picks, `max: Some(n)` for "up to n times", `None` for "any number of times"; "that many" after it (`Amount::ThatMany`) is the number of times paid. The suffix wraps the whole cost list before it

**Status:** settled (b77): Tranquil Frillback's ruling, "you may pay {G} up to three times. That is, you may pay {G}, {G}{G}, {G}{G}{G}, or choose not to pay": one payment whose size is chosen as it is made, as `ManaPer` is one payment whose size is counted ([pay-per]). Not `Repeat` around a `Pay`, which would be a may for each time. Zero times is not paying, so the `May` and a following "when you do" ([paid-one-or-more-times]) keep their usual reading. Primitive Justice's "{1}{R} and/or {1}{G} any number of times" (two costs, each any number of times) is not read: the suffix after "and/or" never reaches this arm
