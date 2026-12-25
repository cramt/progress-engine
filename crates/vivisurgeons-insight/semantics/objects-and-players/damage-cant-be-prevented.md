# [damage-cant-be-prevented]

**Text:** "Damage can't be prevented.", "Combat damage can't be prevented."

**Tree:** `Static::DamageCantBePrevented { combat }`

**Status:** settled: a rule for all damage, or all combat damage, for as long as the permanent is on the battlefield; prevention effects still apply to that damage but prevent none of it (CR 615.12). The one-shot "Damage can't be prevented this turn" stays the effect `DamageCantBePrevented(ThisTurn)`. Leyline of Punishment, Everlasting Torment, Sunspine Lynx, Spider-Punk, Frenzied Baloth (5 corpus abilities). "The damage can't be prevented" after one `Damage` (Skred-style burn) is not read yet: it would be a field of that `Damage`

---

**Text (b124):** "~ deals 5 damage to target white or blue creature. The damage can't be prevented." (Combust, Pinpoint Avalanche), "instead ~ deals 5 damage to that permanent or player and the damage can't be prevented" (Arrow Storm, Lightning Surge, Urza's Rage)

**Tree:** that `Damage` with `unpreventable: true`; no separate node

**Status:** settled (b124): CR 615.12, prevention effects still apply to unpreventable damage but prevent none of it; Combust's ruling says the same of shields made before it was cast. The sentence names one damage, so it is a field of that damage, as "It can't be regenerated" is Destroy's `no_regen` ([no-regen-after]). `parse/effects.rs` reads "the damage can't be prevented" into a carrier that `sentences::unpreventable_after` folds into the damage said just before it, or the last damage of the branch ("instead", "if", an option) that ends just before it; where no damage takes it the line is refused, so the carrier never stays in a tree. Rendered by `syn::damage_unpreventable` as a second sentence or an "and" clause. Near miss in `round_b124::the_damage_cant_be_prevented_is_the_damage_before`: "Destroy target creature. The damage can't be prevented." is refused (it parses, with the carrier left in, when the refusal is dropped). Chancellor lowers only `unpreventable: false`. Unread: Banefire, Demonfire ("this spell can't be countered and the damage can't be prevented" on its own conditional line, naming the damage of another paragraph); Flames of the Blood Hand (breaks later, at "would gain life"); Volcano Hellion ("an amount of damage of your choice"); Lava Burst ("that damage can't be prevented or dealt instead to another permanent or player", a conditional replacement).

---

**Text (b131):** "Damage that would be dealt by this creature can't be prevented." (Malignus, Excruciator), "Combat damage that would be dealt by creatures you control can't be prevented." (Questing Beast)

**Tree:** `Static::DamageCantBePrevented { combat, by: Some(<sources>) }`; `by: None` is every source's, as before

**Status:** settled (b131): the same rule (CR 615.12) for the damage those sources would deal, the way `PreventDamage.by` names the sources of a prevention static (checked: `PreventDamage { combat_only, to, by }` is the only other static over a damage source, and its `by` is the same `Option<Objects>`). Representation: the 5 earlier trees gained `by: None` (proved by rewriting the old snapshot and comparing: 0 other moves). 3 corpus abilities gained. Only "by": "Damage that would be dealt to this creature can't be prevented" is refused (near miss in `damage_by_a_source_cant_be_prevented`). Unread: Whippoorwill and Lava Burst ("dealt to that creature … can't be prevented or dealt instead to another permanent or player", effects), Banefire and Demonfire (as above).
