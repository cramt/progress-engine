# [cant-be-target-of]

**Text:** "Enchanted creature can't be the target of spells or abilities your opponents control.", "Cards in graveyards can't be the targets of spells or abilities.", "Target creature can't be the target of spells or abilities your opponents control this turn."

**Tree:** `Restriction::CantBeTargetOf(Filter)`: the spells and abilities that may not choose it as a target, said as a filter; "target" or "targets" by the restricted subject's number

**Status:** settled: a rule about which spells and abilities may target it (CR 115.1), not a keyword (hexproof and shroud are their own). The spells and abilities are a description, never an object a later reference means, so they are a `Filter`: read as `Objects` they became the nearest binder for Vines of Vastwood's "that creature gets +4/+4". Canopy Cover, Shielding Plax, Ground Seal, Silent Gravestone, Underworld Cerberus, Dennick, Veilstone Amulet, Vines of Vastwood (8 corpus abilities)
