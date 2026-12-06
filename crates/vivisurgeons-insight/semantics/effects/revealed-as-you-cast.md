# [revealed-as-you-cast]

**Text:** "If you revealed a Dragon card or controlled a Dragon as you cast this spell, …" (Draconic Roar, Silumgar's Scorn, Orator of Ojutai, Scaleguard Sentinels, Foul-Tongue Invocation, Dragonlord's Prerogative)

**Tree:** `AsYouCastIt(Or([ThisWay(Reveals { who: You, what }), Past(YouControl(…))]))`

**Status:** settled (b55): the reveal is the spell's own optional additional cost ("As an additional cost to cast this spell, you may reveal a Dragon card from your hand"), so the way of [revealed-this-way] is the cast, which "as you cast this spell" says; the renderer says the pair with one "you". `AsYouCastIt` is existential in backref.rs: an object said there is a description, so "counter that spell" (Silumgar's Scorn) is the target, never the revealed card. Only with "as you cast this spell" after the pair; "or chose a Dragon" (Dragon's Fire) is not read
