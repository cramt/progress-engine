# [other-than-after-type]

**Text:** "sacrifice a creature other than this creature" (Lord of the Pit), "target creature other than this creature" (Serendib Sorcerer), "destroy all creatures other than this creature" (Magister of Worth); in a granted ability, "sacrifice an artifact other than ~" (Dire Flail)

**Tree:** after a kind of type words alone, "other than" opens the objects' post as it does after "you control": `alts: [[Type("creature")]], posts: [OtherThanSelf]`. In a quote, "other than ~" is `Post::OtherThanObject(Granter)`

**Status:** settled (b59): "other" right before "than" is never the state word "other" (each other creature), which had swallowed it and broken 16 lines. Inside a granted ability `~` is the granter (CR 201.5a: the name "refers only to the specific object which is that first ability's source"), so Dire Flail's equipped creature can't sacrifice Dire Flail; `OtherThanSelf` there would be the creature itself. "This creature" in the same quote is still the ability's own source, `OtherThanSelf`
