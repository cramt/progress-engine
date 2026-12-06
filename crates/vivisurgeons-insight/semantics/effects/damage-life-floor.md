# [damage-life-floor]

**Text:** "Damage that would reduce your life total to less than 1 reduces it to 1 instead" (Ali from Cairo, Worship's "If you control a creature, …", Angel's Grace's "Until end of turn, …"), "… to less than 7 reduces it to 7 instead" (Elderscale Wurm)

**Tree:** `Static::DamageLifeFloor { who, floor }`, `Effect::DamageLifeFloor { who, floor, dur }` for a duration; a condition wraps it as `If`/`AsLongAs`, as for any replacement. The two numbers must be one: "to less than 1 reduces it to 2" stays unread

**Status:** settled (b60): a replacement on the result of damage (CR 614.1a, "instead"), not a prevention: the rulings of Worship, Angel's Grace and Elderscale Wurm say the damage is still dealt (lifelink, "damage dealt" triggers and commander damage still count), loss of life that isn't damage is untouched, and a life total already below the floor drops as normal (CR 120.3a). 8 corpus abilities
