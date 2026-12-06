# [other-than-it]

**Text:** "put a +1/+1 counter on target creature you control other than that creature" (Pawpatch Recruit)

**Tree:** `Post::OtherThanObject(<reference>)`, the reference bound as any other ([binders])

**Status:** settled (b51): not the one object the reference names. Only a reference ("that creature", "that permanent"), not "other than a basic land card" (`Post::OtherThan`, a filter) nor "other than that creature or this Equipment" (two objects). "Other than the chosen creature" waits: Loki, Lord of Misrule's "becomes a copy of that creature" after it binds each creature to itself
