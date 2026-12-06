# [attacks-next-turn]

**Text:** "+2: Up to one target creature an opponent controls attacks ~ during its controller's next turn if able." (Kytheon, Hero of Akros // Gideon, Battle-Forged)

**Tree:** `Restrict { what, rule: Restriction::AttacksNextTurn(whom), dur: Permanent }`: `whom` is what it attacks

**Status:** settled: a requirement (CR 508.1d) on the declare attackers step of one turn, named by the rule itself, so the restriction's own `dur` adds nothing. "Its controller" is whoever controls the creature then: the ruling says a creature that changes controllers attacks during its new controller's next turn, so the turn isn't fixed when the ability resolves. If it can't attack Gideon, it needn't attack (ruling). 1 corpus tree (b40)
