# [mill-one-or-more]

**Text:** "If an opponent would mill one or more cards, they mill that many cards plus four instead." (The Water Crystal), "… they mill twice that many cards instead." (Bruvac the Grandiloquent)

**Tree:** `Replacement { event: MillsOneOrMore(AnOpponent), instead: [Mill { who: That, n: Plus(ThatMany, 4) }] }` (`Twice(ThatMany)` for Bruvac)

**Status:** settled (b101): as `DrawsOneOrMore` reads "would draw one or more cards", the event is one instruction to mill, however many cards it mills (CR 701.17a: to mill a number of cards, a player puts that many cards from the top of their library into their graveyard), and "that many" is that number. "That player" is the opponent the event names. Only "mill one or more cards": "would mill a card" is not read as this event (unit test). Siblings swept (grep of baseline.snap.unparsed for "would mill"): these two lines, both read now.
