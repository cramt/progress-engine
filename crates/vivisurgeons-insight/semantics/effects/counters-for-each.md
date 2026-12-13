# [counters-for-each]

**Text:** "This creature enters with two +1/+1 counters on it for each other nontoken Human you control." (Hamlet Vanguard), "… for each creature that convoked it" (Ancient Imperiosaur), "… for each time it was kicked" (Vodalian Mindsinger), "Converge — This creature enters with two +1/+1 counters on it for each color of mana spent to cast it." (Glinting Creeper)

**Tree:** `EntersWithCounters { n: Twice(<the per-each amount>) }`: `Twice(CountOf(..))`, `Twice(TimesKicked)`, `Twice(ColorsOfManaSpentToCast(..))`; `Thrice` for three

**Status:** settled (b101): "N counters for each X" is N times the number of X, put on as the permanent enters (CR 614.1c, one replacement, one event), as "a counter for each X" is the count itself. Only two and three, the multipliers an `Amount` can say (`Twice`, `Thrice`); "four … for each" is still refused (unit test; no card says it). The renderer says it back as "two +1/+1 counters on it for each …" for those three per-each amounts, or as the count it is (Sin, Unending Cataclysm's "X +1/+1 counters on it, where X is twice the number of counters removed this way", the same tree), through `syn::for_each_count`. Siblings (grep of the b101 snapshot's unparsed lines for "enters with (two|three) … on (it|him|her) for each"): 7 lines, 4 read now; Clay Champion ("three … for each {G}{G} spent to cast it"), Gluttonous Hellkite (the cast trigger's line before it breaks first) and The Swarmlord ("for each time you've cast your commander from the command zone this game") still unread.

---

**Text:** "It enters with three +1/+1 counters on it for each creature card exiled this way." (Mimeoplasm, Revered One), "that creature enters with an additional +1/+1 counter on it for each Dog and/or Wolf you control" (Torgal, A Fine Hound)

**Tree:** the effect `EntersWithCounters` takes the same amount as the static: `n: Thrice(CountOf(<creature cards Marked(Exiled)>))`, `n: Additional(CountOf(<Dogs and Wolves you control>))`, never a trailing `ForEach` over what it counts

**Status:** settled (b102): the same reading as the static entry (one replacement, one event, CR 614.1c), shared through `statics::counters_for_each`. The effect arm read up to "on it" and left "for each" to the generic trailing loop, so Mimeoplasm's counters went on each exiled card (`Bound(1)` inside the pass) and Mimeoplasm entered as a 0/0 (b101 siblings review), and Torgal's was N replacement effects. Sweep of the b102 snapshot for `ForEach` around `EntersWithCounters`: those 2 trees, both moved. Unparsed siblings: Thromok the Insatiable's reminder ("X +1/+1 counters on it for each of those creatures", X times a count, which no amount says).
