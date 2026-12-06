# [delayed-same-clause]

**Text:** "Return enchanted creature card to the battlefield …. When this Aura leaves the battlefield, that creature's controller sacrifices it."

**Tree:** `DelayedWhen { Leaves(this Aura), [Sacrifice { who: ControllerOf(that creature), what: that creature }] }`

**Status:** settled: a delayed trigger refers to the particular object the ability that created it named (CR 603.7c), and its own event's object is not what a reference inside its clause points back to; Animate Dead's ruling: "if the creature's still on the battlefield, its controller will sacrifice it". "It" said after "that creature" in one clause is that creature, so the tree holds the typed object twice where it held a bare `Bound`, whose nearest object was the Aura. Animate Dead, Dance of the Dead; the pronoun is `syn::again_it`
