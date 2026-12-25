# [any-other-target]

**Text:** "any other target"

**Tree:** `Quant::AnyOtherTarget { than }`, or `AnyTarget` with `Adj::OtherThan(<the damage's source>)`

**Status:** settled (b98): "other" excludes what the sentence named before it, read as [other-target] reads `OtherTarget`'s. After an earlier target that could be a creature, planeswalker, battle or player, `than: EarlierTargets` (CR 115.3: without "other" one object could be chosen for each "target"): The Brothers' War, Arc Trail, Boulder Dash, Explosive Welcome ("any target and … any other target"), Bond of Passion (after "target creature"), Burn Together and Special Move's Foot Toss (after "target creature you control", which deals the damage). With no earlier target and an object other than the card dealing the damage, "other" excludes that object, as [other-than-source] reads Chandra's Ignition: Pain for All's "enchanted creature deals damage equal to its power to any other target" is `AnyTarget` with `OtherThan(Bound)` naming the enchanted creature, since the Aura can't be any target anyway. Otherwise `than: Source`: Black Panther, Red Hulk, Screaming Nemesis, Invasion of Tarkir and Invasion of Ulgrotha deal the damage themselves. Set after parsing by `lib.rs`'s `other_targets`. A modal ability's modes are read apart ([mode-scope], b99): Foot Toss's "any other target" excludes Foot Toss's own creature, never Dash Attack's. Unread siblings (they break elsewhere): Self-Destruct (after "Target creature you control", so `EarlierTargets`), Phyrexian Vindicator and Iron Fist's granted ability (the source).

---

**Text:** "~ deals 4 damage to any target and 3 damage to each of up to two other targets." (Drakuseth, Maw of Flames)

**Tree:** `AnyOtherTarget { n: N(2), up_to: true, than: EarlierTargets }`; "any other target" is `n: N(1), up_to: false`

**Status:** settled (b129): `AnyOtherTarget` carries `n` and `up_to` as `AnyTarget` does (representation, 14 trees), and "<amount> other targets" with an amount other than one reads it in `parse/objects.rs`'s "two targets" arm, `other_targets` then setting `than` as for the single form. Drakuseth's ruling: "You can't choose the same target multiple times to have it be dealt 6, 7, or 10 damage." Only before "targets": "each of up to two other target creatures" stays `OtherTarget` (near miss in `round_b129::each_of_up_to_two_other_targets_excludes_the_first_target`, which fails with "targets" made optional). 1 ability. Unread: none with "other targets"; Black Hole and Clay Champion say "other target creatures" and break elsewhere.
