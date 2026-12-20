# [static-is-a]

**Text:** "Enchanted land is a 3/3 black Ooze creature. It's still a land.", "This Case is a 4/4 Gorgon creature with deathtouch and lifelink in addition to its other types"

**Tree:** `Static::IsA { what, pt, types, has, keeps }`, the fields of `Effect::Becomes` without a duration

**Status:** settled: the static makes it what "becomes" would, for as long as it applies; the size is its base power and toughness (CR 613.4b), "still a land" and "in addition to" keep its other types (CR 205.1b). Only with a size and a creature type; "is a Swamp" stays `AlsoIs`/`Is`

---

**Text:** "As long as Grist isn't on the battlefield, it's a 1/1 Insect creature in addition to its other types." (Grist, the Hunger Tide)

**Tree:** `AsLongAs { cond: Not(Is { SelfRef, In(Battlefield) }), then: [IsA { what: SelfRef, pt: 1/1, types: [Insect, creature], keeps: OtherTypes }] }`; "it's" is the subject and verb, contracted, as for `AlsoIs`

**Status:** settled (CR 113.6b, the Scryfall rulings): an ability that says the zones it works in works only there, so this static works in the hand, the library, the graveyard, exile and on the stack, and not on the battlefield, where Grist is a planeswalker and nothing else. Off the battlefield it is a legendary planeswalker creature, Grist Insect, 1/1: a creature card for a tutor or a count of creature cards in a graveyard (the −5's ruling counts Grist), a creature spell as it is cast. Tagged `otag:unique-cr-reference`, so coverage leaves it out
