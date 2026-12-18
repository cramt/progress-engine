# [put-one-of-each]

**Text:** "You may put a creature card and/or a land card from among them into your hand" (Kiora, Master of the Depths, In the Presence of Ages, Relentless Pursuit, Sludge Titan; an enchantment card: Benefaction of Rhonas), "… from among them onto the battlefield" (Ojer Kaslem; a Saga card: Eivor, Wolf-Kissed), "… from your hand onto the battlefield" (Michelangelo, Improviser, Yuna's Decision)

**Tree:** one `Move` per kind, each of `UpTo(N(1))` card of that kind, the zone said after the last object (`FromAmong`, `In(Hand(You))`) on each, all inside the one `May`; rendered as the moves one by one, taking the printed sentence through one named rewrite (`syn::put_one_of_each`)

**Status:** settled (b113): "and/or" between two cards each with "a" lets the player put either, both or neither ([search-and-or] reads a search the same way), and one verb said for several objects is one effect per object, as "destroy target artifact and target enchantment" is ([listed-objects]); the moves are one instruction, so the cards move at once. Read only when every object is "a <kind> card" (near miss in unit test `put_one_of_each`: "a creature card and/or up to two land cards" is refused). Unread: the same list after "reveal" or "choose" (Gift of the Gargantuan, Kaalia, Zenith Seeker, Harper Recruiter, Explore the Vastlands, Green Sun's Twilight)
