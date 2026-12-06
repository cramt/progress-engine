# [tied-for-extreme]

**Text:** "Destroy target creature if it has the least power or is tied for least power among creatures on the battlefield." (Wretched Banquet), "if it has the greatest power or is tied for greatest power among …"

**Tree:** `AmountIs { n: PowerOf(it), op: Le, value: Amount::Least { stat, among } }` (`Ge` and `Amount::Greatest` for the greatest)

**Status:** settled (b49): with the tie said, the condition is that nothing among them has less (more), which the amount comparison says exactly; no post or flag is needed. Read only when both ends and both stats agree; "has the least power among …" without the tie stays unread, since alone it may mean strictly least
