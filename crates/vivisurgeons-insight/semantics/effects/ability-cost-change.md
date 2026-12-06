# [ability-cost-change]

**Text:** "Activated abilities of artifacts you control cost {1} less to activate", "Exhaust abilities of other permanents you control …"

**Tree:** `Static::AbilityCostChange { kind, of, by, less }`

**Status:** settled: the cost of each such ability of those objects. "Cycling abilities you activate cost {2} less" is `Static::ActivatedCostChange { kind, who, by, less }`: every such ability that player activates, a cycling card in hand among them, which no object of theirs names (CR 602.2, 113.8; Fluctuator, Silver-Fur Master, the equip-discount creatures). Equip and ninjutsu are ability kinds as cycling is (CR 702.6a, 702.49a). "… of Equipment you control that target this creature" does not parse: the targeting is the ability's, and the tree has no place for it
