# [minimum-deck-size]

**Text:** "Companion — Your starting deck contains at least twenty cards more than the minimum deck size" (Yorion, Sky Nomad)

**Tree:** `AmountIs { n: CountOf(cards In(StartingDeck(You))), op: Ge, value: Plus(MinimumDeckSize, 20) }`, `Amount::MinimumDeckSize`

**Status:** settled: CR 100.2a, a constructed deck's minimum size is 60 cards; the companion condition (CR 702.139) counts the starting deck against it
