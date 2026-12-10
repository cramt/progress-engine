# [targets-beyond-the-first]

**Text:** Strive's "This spell costs {2}{R} more to cast for each target beyond the first." (Twinflame, Call the Coppercoats), Fireball's "This spell costs {1} more to cast for each target beyond the first."

**Tree:** `Static::CostChangePer { what: SelfRef, per: Minus(NumberOfTargets(SelfRef), N(1)), .. }`

**Status:** settled (b96): the count is the targets the spell has as it is cast, the number chosen in CR 601.2c, less one; the cost increase is part of the total cost locked in by CR 601.2f. Twinflame's ruling: "It's legal to cast such a spell with no targets" and "You can't choose the same target more than once for a single strive spell", so each target counts once; with no targets the count is below zero and adds nothing (CR 107.1b, zero is used). Fireball's ruling prices three targets at {2} more. Only "this spell" takes it: the targets are the spell's own. "beyond the second" or any other ordinal is not read. The keywords Rampage ("for each creature blocking it beyond the first") and Escalate ("for each mode chosen beyond the first") keep their own nodes; Johtull Wurm and Jungle Wurm's spelled-out "for each creature blocking it beyond the first" are not read by this row.

---

**Text:** "Spells you cast cost {1} less to cast for each target." and "Spells your opponents cast cost {1} more to cast for each target." (Hinata, Dawn-Crowned)

**Tree:** `Let { bind: [spells …], ability: Static([CostChangePer { what: Introduced(0), per: NumberOfTargets(Bound(0)), .. }]) }`: each such spell's own targets, bound as Hum of the Radix's "for each artifact its controller controls" binds the spell

**Status:** settled (b97): Hinata's ruling: the abilities "count the number of players or objects that are targets of a spell as it is cast, not the number of times the card text uses the word "target"" (one creature targeted twice: {1} less; two creatures: {2}). `NumberOfTargets` is that count of different players and objects; for Strive it is the same number, since a strive spell can't target one thing twice. Only for spells (a card in hand has no targets; the near miss). Unread: Phyrexian Purge's "This spell costs 3 life more to cast for each target": a life cost, which `CostChangePer`'s mana can't hold.
