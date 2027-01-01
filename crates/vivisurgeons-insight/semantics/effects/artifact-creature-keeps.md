# [artifact-creature-keeps]

**Text:** "becomes an artifact creature", "becomes a 2/2 Construct artifact creature"; the static "is an artifact creature" (March of the Machines, Animate Artifact, War Balloon, Grond, Midnight Mangler, Phoenix Fleet Airship)

**Tree:** `Keeps::OtherTypes`, and `AllButSubtypesOfSet` with creature types; the static is `Static::AlsoIs { types: Listed([artifact, creature]) }`, never a replacing `Static::Is`

**Status:** settled: CR 205.1b, "an 'artifact creature'" keeps all its prior card types and subtypes, a "[creature type] artifact creature" all but its creature types, which it replaces (26 corpus trees: the Chimeric artifacts, the Totems, Kenku Artificer). `BecomesSized` (Karn) now says it too. "In addition to its other types" said or not is a `syn` entry

Static form (b159): "Each noncreature artifact is an artifact creature with power and toughness each equal to its mana value" is `[AlsoIs { artifact creature }, BasePtEqual]`, as Ensoul Artifact's "is a creature … in addition to its other types" is. CR 205.1b, and March's own ruling: "If a noncreature artifact is also another card type, such as enchantment or land, it will retain those types in addition to being an artifact creature." A replacing `Is` made an animated artifact land stop being a land (b158 review). The renderer says "in addition to its other types" or not (`syn::keeps_implied`), as for `Becomes`. Six trees moved: those six cards. Only card types with nothing else: Darksteel Mutation's "Insect artifact creature … loses all other … card types" stays `Is`, and so does "is an enchantment creature" (near miss in `round_b159`). Chancellor's special case for the `Is` is gone; its `AlsoIs` arm adds the types.
