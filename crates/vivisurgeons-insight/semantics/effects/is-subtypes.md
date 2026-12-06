# [is-subtypes]

**Text:** "Enchanted creature is a Treefolk with base power and toughness 0/4", "is a black Dragon", "During your turn, this creature is a Bear"

**Tree:** `Static::Is { types: TypeSet::Subtypes(…) }` whenever the words name a subtype and no card type, a color among them

**Status:** settled: setting a subtype replaces only the subtypes of its set (CR 205.1a), so the creature stays a creature, and a color set with it replaces its colors (CR 105.3). Blood Moon's "are Mountains" already read so; the same words after "is a" with more predicates read `Bounds`, a type list with no card type: Eye of Nidhogg, Lignify, Nim Deathmantle, Ichthyomorphosis, Noggle the Mind, Retro-Mutation, Spider-Man No More, Circle of the Moon Druid
