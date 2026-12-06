# [search-and-or]

**Text:** "search your library for a card named Alpine Watchdog and/or a card named Igneous Cur, reveal them, put them into your hand" (Alpine Houndmaster), "for an Aura card and/or an Equipment card" (Axgard Armory), "for a Forest card and a Plains card, put them onto the battlefield tapped" (Krosan Verge)

**Tree:** `Search { what, and }`, one object per card; "and/or" makes each `UpTo(N(1))`, rendered "a … and/or a …" when every searched object is up to one. A "them" or "those cards" after such a search, and after any reveal or move of them since, is `Bounds` of every searched card (`syn`-free: the parser marks it `Listed`, `searched_both`)

**Status:** settled: "and/or" lets you find either card or both (and CR 701.23b: a searching player need not find a card even when one is there), so each is up to one, and a card named in a name is never split from the "and/or" that joins two names. "Them" is every card the search found: it read the last searched card alone, so Krosan Verge, Corpse Harvester and Yasharn put only their second card onto the battlefield or into hand (b42: 4 corpus trees corrected, 2 lines parsed). Aang's Journey's "Reveal those cards" in the sentence after an "instead" search is not reached
