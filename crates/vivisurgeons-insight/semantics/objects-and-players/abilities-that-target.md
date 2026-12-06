# [abilities-that-target]

**Text:** "Equip abilities you activate that target this creature cost {3} less to activate", "Activated abilities of Equipment you control that target this creature cost {1} less to activate"

**Tree:** `ActivatedCostChange` / `AbilityCostChange` with `targeting: Some(<object>)`; `None` for every other cost change

**Status:** settled: an ability targets as it is activated (CR 602.2b, 601.2c), so whether the change applies is known before costs are paid, and only abilities that target the object get it. The object belongs to the change, not to the Equipment the abilities are of: "Equipment you control that target this creature" is not Equipment that targets (Fervent Champion, Dwarven Mauler, Helitrooper, Cloud, Planet's Champion, Strong Back, Bladegraft Aspirant; 6 corpus abilities). "Abilities your opponents activate that target a Merfolk you control" names no kind of ability and is still unread
