# [supertype-is-added]

**Text:** "Lands you control and land cards in your library are basic" (Rootpath Purifier), "Enchanted permanent is legendary" (In Bolas's Clutches), "All nonland permanents are legendary" (Leyline of Singularity), "Enchanted land is snow" (Glittering Frost), "Permanents with ice counters on them are snow" (Rimefeather Owl)

**Tree:** `Static::AlsoIs { what, types: Listed([Supertype(..)]) }` whenever the static's list holds supertypes and nothing else; a list with any card type, subtype or color in it stays `Static::Is`. The renderer says no "in addition to its other types" after a supertype-only `AlsoIs`

**Status:** settled: CR 205.4b, "Changing an object's supertypes won't change its card types or subtypes. When an object gains or loses a supertype, it retains any other supertypes it had", and Rootpath Purifier's ruling, "a land card that is legendary will be both basic and legendary". `Static::Is` replaces what it lists, so a supertype in it would strip the object's other supertypes. The [keeps-supertypes] row is the same rule for a `Becomes` effect (`Keeps::OtherTypes` where only a supertype is set). Guard `parse/statics.rs::is_static`; near miss "Enchanted permanent is a legendary artifact" (a card type beside the supertype) stays `Is` (`round_b122::a_supertype_alone_is_added`)
