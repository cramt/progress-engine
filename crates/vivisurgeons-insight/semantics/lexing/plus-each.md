# [plus-each]

**Text:** "Target player draws X cards plus an additional card for each time they've cast a commander from the command zone this game" (Commander's Insight)

**Tree:** `Draw { n: Amount::PlusEach(X, TimesCast { who: That, … }) }`: one draw of the sum

**Status:** settled: one draw of X + n cards, not a draw then a repeat; "they" is the target player. Read only after "draws"
