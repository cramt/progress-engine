# [keyword-cost-reduced]

**Text:** "Its foretell cost is equal to its mana cost reduced by {2}" (Dream Devourer, Bohn, Beguiling Balladeer), "Its miracle cost is equal to its mana cost reduced by {4}" (Aminatou, Veil Piercer), "sacrifice it unless you pay its mana cost reduced by {2}" (Flash); "sacrifice this creature unless you pay its mana cost" (Pendrell Flux, Disruption Aura, Essence Leak)

**Tree:** `Cost::ManaCostLess { of, less: Mana }`, beside `Cost::ManaCostOf(of)` with no reduction. The object is the reference the resolver binds: `Itself` for a granted keyword's cost ([keyword-cost-its]), Flash's `Bound(0)` (the creature card it put onto the battlefield), a granted upkeep trigger's `SelfRef` (the permanent the ability was granted to). Only generic mana is read: "reduced by {W}" (CR 118.7c, which no card in the corpus uses) is refused. "its" renders through `possessive_of`.

**Status:** settled (b111): CR 118.7a, "Effects that reduce a cost by an amount of generic mana affect only the generic mana component of that cost", so `less` is generic mana taken off the mana cost's generic part, and the colored part stays. Unread: "Its foretell cost is its mana cost reduced by {2}" (Ethereal Valkyrie: "is", not "is equal to", after "It becomes foretold").
