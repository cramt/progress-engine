# [has-no-abilities]

**Text:** "{T}: Return target creature card from your graveyard to the battlefield. It's a Skeleton in addition to its other types and has no abilities. Activate only as a sorcery." (Xu-Ifit, Osteoharmonist)

**Tree:** `[Move, IsNow { what: Bound(0), types: [Subtype("skeleton")], keeps: OtherTypes }, Loses { what: Bound(0), lost: [All { other: false, of: Abilities }], dur: Permanent }]`, the shape Bronzehide Lion's "It's an Aura enchantment … and it loses all other abilities" already has. Named rewrite [has-no-abilities] (`syn::has_no_abilities`): the round trip accepts "has no abilities" for "loses all abilities", the subject said once after what it is.

**Status:** settled (b155): CR 613.1f, ability-removing effects apply in layer 6, and "has no abilities" removes every ability as "loses all abilities" does. Only after an `IsNow`: "It gains haste and has no abilities" is refused (near miss in `round_b155::has_no_abilities_after_what_it_is`). Siblings at b155: no other unparsed line says "has no abilities"; the copy exceptions "except it's a Wall … and has defender" (Wall of Stolen Identity) are a different node.
