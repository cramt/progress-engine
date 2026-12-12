# [blocked-by-at-least]

**Text:** "This creature can't be blocked except by three or more creatures." (Pathrazer of Ulamog, Guile, Gorilla Berserkers, Phyrexian Colossus, Rampaging Ceratops, Relentless X-ATM092, Troll of Khazad-dûm), "Each creature you control with menace can't be blocked except by three or more creatures." (Sonorous Howlbonder)

**Tree:** `Restrict { rule: CantBeBlockedByFewerThan(3) }`

**Status:** settled (b101): a restriction on the declaration of blockers, which a block by fewer than three creatures disobeys (CR 509.1b: "If any restrictions are being disobeyed, the declaration of blockers is illegal"). Not `CantBeBlockedExceptBy(Filter)`, which says what kind of creature may block, one by one; this counts the blockers. Menace is the same rule for two and stays a keyword. With Sonorous Howlbonder's menace both hold, and "Different evasion abilities are cumulative" (CR 509.1b), so three or more satisfies both. Only a number above one: "except by one or more creatures" is not read (unit test). Read now: 10 lines on 10 cards, these and Underworld Cerberus, and Hexmark Destroyer's "except by six or more creatures" (grep of baseline.snap.unparsed for "can't be blocked except by <number> or more", reminder text left out: no line left unread).
