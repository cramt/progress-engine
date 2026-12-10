# [targets-beyond-the-first]

**Text:** Strive's "This spell costs {2}{R} more to cast for each target beyond the first." (Twinflame, Call the Coppercoats), Fireball's "This spell costs {1} more to cast for each target beyond the first."

**Tree:** `Static::CostChangePer { what: SelfRef, per: Minus(NumberOfTargets(SelfRef), N(1)), .. }`

**Status:** settled (b96): the count is the targets the spell has as it is cast, the number chosen in CR 601.2c, less one; the cost increase is part of the total cost locked in by CR 601.2f. Twinflame's ruling: "It's legal to cast such a spell with no targets" and "You can't choose the same target more than once for a single strive spell", so each target counts once; with no targets the count is below zero and adds nothing (CR 107.1b, zero is used). Fireball's ruling prices three targets at {2} more. Only "this spell" takes it: the targets are the spell's own. "beyond the second" or any other ordinal is not read. The keywords Rampage ("for each creature blocking it beyond the first") and Escalate ("for each mode chosen beyond the first") keep their own nodes; Johtull Wurm and Jungle Wurm's spelled-out "for each creature blocking it beyond the first" are not read by this row.
