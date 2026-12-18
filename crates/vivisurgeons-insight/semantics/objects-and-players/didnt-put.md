# [didnt-put]

**Text:** "If it's a land card, you may put it onto the battlefield. If you don't put the card onto the battlefield, put it into your hand"

**Tree:** `If { cond: Not(ThisWay(Puts { who, what, to })) }`, a sibling of the branch before, never inside it

**Status:** settled: the card goes to hand whether the "if" before failed or the option was declined, so this is no `IfYouDont` (which follows only a declined option) and the branch rule never takes it in (Risen Reef, Scholar of New Horizons, Gathering Stone; 20 corpus abilities). It is the branch's that brought the card in by other means, a reveal or a search, since the card exists only there: Whiskervale Forerunner's "You may reveal a creature card …. You may put it onto the battlefield if it's your turn. If you don't put it onto the battlefield, put it into your hand" is all inside the reveal's `May`. Not "If you don't put a card into your hand this way" (Courier of Comestibles), an indefinite that holds when the option was declined. "If you don't cast it (this way)" is the same of a cast the ability offered: `Not(ThisWay(Casts { You, … }))`, as "if you didn't cast it this way" already read (Descendants' Path, Rashmi and Ragavan). A bare "If you don't," after an option offered under a trailing "if" is the same ([didnt-option], named rewrite `syn::dont_alone`): "You may cast the exiled card without paying its mana cost if it's an instant spell with mana value 2 or less. If you don't, put that card into your hand" (Discover the Impossible, Breaching Dragonstorm, Reason // Believe, Fishing Gear) is `Not(ThisWay(Casts | Puts))`, since the card goes to hand when the "if" fails too. "Draw a card if you control …. If you don't draw a card this way, put a +1/+1 counter on this creature" (Trade Route Envoy) is `Not(ThisWay(Draws(You)))`, a sibling of the conditional draw: the counter is put whether the "if" failed or not

---

**Text:** "If you didn't put a card into your hand this way, draw a card" (Adventure Awaits, Contagious Vorrac, Blossom Prancer, Inscribed Tablet), "If you didn't put a card onto the battlefield this way" (Rulik Mons), "If you didn't put the revealed card onto the battlefield this way" (Break Out)

**Tree:** the same `Not(ThisWay(Puts { You, what, to }))`, through the named rewrite `syn::didnt_cast` (past tense, "this way" said), as "if you didn't cast it this way" reads

**Status:** settled (b111): the tense changes nothing; the put asked about is the one the ability offered, so it is the same condition. The past form must say "this way" (the near-miss test refuses it bare).
