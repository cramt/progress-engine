# [full-party]

**Text:** "At the beginning of combat on your turn, if you have a full party, …" (Archpriest of Iona, Nalia de'Arnise, Nimble Trapfinder, Squad Commander), "If you have a full party, … instead." (The Destined Black Mage, The Destined White Mage, The Destined Thief, The Destined Warrior), "If you have a full party, you may cast …" (Coveted Prize), "As long as you have a full party, …" (Multiclass Baldric)

**Tree:** `Condition::AmountIs { n: PartySize(You), op: Eq, value: N(4) }`, the party count [party] already reads, at its most. The renderer says it spelled out ("the number of creatures in your party is four") or as Oracle's shorthand "you have a full party" through the named rewrite `syn::full_party`.

**Status:** settled (b106). A party is up to one each Cleric, Rogue, Warrior and Wizard you control (CR 700.8), so its number is "between zero and four" (CR 700.8a), and the cards' ruling says it: "This is true if the number of creatures in your party is four." No new node: a full party is that number at four. Near miss in unit test `full_party_is_four_and_the_thief_does_not_discard`: "if you have a party" is not read. Unread in .unparsed: Linvala, Shield of Sea Gate (breaks later, at "choose target nonland permanent"). The ability word "Full Party —" (one card) is a label, not this condition.
