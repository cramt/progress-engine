# [other-than-self-and]

**Text:** "Until end of turn, creatures other than ~ and the chosen creature get -2/-2." (Zenos yae Galvus's My First Friend)

**Tree:** `posts: [OtherThanSelf, OtherThanObject(<the reference>)]`

**Status:** settled (b143): other than each of the two, so two posts, each holding of the object; the renderer says "other than" once over the pair. Only this card and one object referred back to: "other than this creature and target creature" stays unread (near miss in `round_b143`). The reference binds as any does (`Bound(0)`, the chosen creature here); [other-than-it]'s refusal of "other than the chosen creature" alone (Loki, Lord of Misrule) is not touched. +1 ability, and Zenos's "When the chosen creature leaves the battlefield" moved from `Unresolved` to `LinkedBound { line: 0, binder: 0 }` now that its line 0 binds it (lint unresolved-reference 10 -> 9).
