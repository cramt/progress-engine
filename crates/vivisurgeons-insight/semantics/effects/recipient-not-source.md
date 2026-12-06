# [recipient-not-source]

**Text:** "~ deals 3 damage to target creature. If that creature has a +1/+1 counter on it, ~ deals 5 damage to it instead" (Bring Low, Electrostatic Bolt, Lightning Dart, Purifying Dragon), "That creature's controller may have this artifact deal 1 damage to it" (Requiem Monolith), "~ deals twice X damage divided as you choose among them instead" (Shatterskull Smashing)

**Tree:** `Damage { source: SelfRef, to: Bound(0) /* target */ }`

**Status:** settled (b57): a reference that is itself what a `Damage` is dealt to (or what a `DamageDivided` divides among) is never that same damage's source when another candidate fits; English says that as "itself". An object said inside the recipient may be the source: "that creature deals damage equal to its power to its controller" (Ana Battlemage) is the creature's own controller, and "the player or planeswalker it's attacking" (Myr Battlesphere) is what the card attacks
