# [suspend-each]

**Text:** "For each nonland card exiled this way, put a number of time counters on that card equal to its mana value. If it doesn't have suspend, it gains suspend." (The Parting of the Ways)

**Tree:** the suspend sentence joins the loop: `ForEach { then: [PutCounters, If { cond: Is(WithoutKeyword("suspend")), then: [Modify gains suspend] }] }`

**Status:** settled (b59): "it" is the card the pass put counters on, so each exiled card that lacks suspend gains it. Read outside the loop the test was of the whole pile (lint plural-bound-property). Only the suspend sentence: any other keyword after a loop stays its own
