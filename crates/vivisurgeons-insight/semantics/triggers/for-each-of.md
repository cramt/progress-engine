# [for-each-of]

**Text:** "Exile all other cards revealed this way, and you lose 1 life for each of the exiled cards" (Spoils of the Vault), "You gain 1 life for each of those creatures" (Bounding Felidar)

**Tree:** a trailing "for each of <reference>" is what "for each <objects>" makes, over the reference's binder: the verb's amount `CountOf(<reference>)` for one life gain or loss ([for-each-is-the-amount]), a trailing `ForEach` otherwise; "of" is read only before a reference (what `pronoun` takes, as the leading "For each of those cards," does), so "for each of your opponents" stays unread

**Status:** settled (b63): "each of them" and "each of the exiled cards" name the same objects as "each exiled card"; the reference binds as any other ([binders]). 2 corpus lines. The renderer says the reference singular ("for each of that exiled card"), as it does every `Bound` to a set; the round trip passes it, a known leniency
