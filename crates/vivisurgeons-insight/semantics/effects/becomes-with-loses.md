# [becomes-with-loses]

**Text:** "Target creature becomes a Treasure artifact with "{T}, Sacrifice this artifact: Add one mana of any color" and loses all other card types and abilities" (Vraska, Betrayal's Sting)

**Tree:** `Becomes`, the `GrantAbility` of each quoted ability, then `Loses { lost }`, one subject and duration

**Status:** settled (b74): one effect of one subject, what it becomes and has, then what it loses (CR 613.1d-f); "other" is said of every characteristic listed, so the abilities it loses are those but the granted one. Read only after a quoted ability and before "all" ("and loses flying" is not this rule's; near-miss test). The `GrantAbility` and `Loses` after the `Becomes` keep the target's "creature" filter, the noun it was said with, and act on the permanent all the same ([backref]: a bound reference's filter is never rechecked, b76). A plural reference that names its noun is read too: "the chosen permanents become Treasure artifacts with "…" and lose all other abilities" (Kitesail Larcenist, b82, 1 ability); a bare "they become …" still is not, its number unsaid
