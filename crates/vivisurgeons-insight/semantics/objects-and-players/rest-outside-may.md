# [rest-outside-may]

**Text:** "You may reveal up to two creature and/or land cards from among them, then put the rest on the bottom of your library in a random order" (Zimone's Experiment), `It gains "At the beginning of your end step, return this creature to its owner's hand." Then put the rest of the cards revealed this way on the bottom of your library` (Aethermage's Touch)

**Tree:** "put the rest …" after a `may` is never the `may`'s, joined by ", then" in its sentence or as the next sentence; a quoted ability ending in a period ends its sentence, so a "Then" after the closing quote starts a new one

**Status:** settled: the rest are the cards not picked, and they go whether or not the option was taken (Aethermage's Touch's ruling: "if you choose not to put a revealed creature card onto the battlefield, all the revealed cards go on the bottom of your library"), as [branch-owns-new-object] already says for "Put the rest …" said alone. Zimone's "then put the rest" read as one more step of the option, and Aethermage's "Then" joined the quoted ability's sentence, which the branch took. The `With` of what was picked stays around the `may` ([branch-binds]: the rest outside says it) (b41: 2 corpus trees, and Fall of Gil-galad's "Then that creature fights …" is its own sentence, the same tree)

---

**Text:** "You may reveal up to two creature cards with mana value X or less from among them, where X is the number of creatures that convoked this creature. Put the revealed cards into your hand, then shuffle." (Knight-Errant of Eos)

**Tree:** a sentence after a `may` that moves "the revealed cards", "the exiled card" (a bare reference with a `Marked` post) is never the `may`'s; the `With` of the cards picked stays around the `may`, as for "the rest" above: `With { bind: [UpTo(N(2)) …], then: [May { Reveal }, Move { Bound(0) Marked(Revealed) }, Shuffle] }`

**Status:** settled (b102): the cards a past-tense mark names are whatever was revealed or exiled, none if the option was declined, so moving them asks nothing of the choice, and what the sentence says after them (the shuffle) happens either way. The branch rule took the whole sentence because the reference read as one back to the option's new object, so declining the reveal skipped the shuffle and left the six looked-at cards on top (b101 review). "Put that card into your hand" (no mark) still joins the option: "that card" is the one picked, which exists only if it was (unit test `revealed_cards_after_may_are_not_its`). Siblings (grep of the b102 snapshot and its unparsed lines for "may reveal|exile|choose|sacrifice|discard … . Put|Return|Exile the|all revealed|exiled|chosen|sacrificed|discarded card"): Knight-Errant alone, 1 tree; Zimone's Experiment's "all … revealed this way" (`All`, not a reference) was already outside.
