# [spend-lasts-with-play]

**Text:** "You may play those cards for as long as they remain exiled, and you may spend mana as though it were mana of any color to cast them", "You may cast it this turn, and mana of any type can be spent to cast that spell"

**Tree:** `SpendAsAnyColor { uses, dur }` with the `dur` of the `Cast` said before it in the sentence

**Status:** settled: the mana is spent to cast what the play permission lets you cast, so the spend permission lasts as long; the text says the duration once, with the play permission, so the renderer says it there only. Opposition Agent, Hostage Taker, Gonti, Thief of Sanity, Dire Fleet Daredevil (17 corpus trees take a duration other than `Permanent`). One in a sentence of its own after "If you cast a spell this way" is a different template, still `Permanent`
