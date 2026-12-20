# [different-name-than]

**Text:** "exiles cards from the top of their library until they exile a nonland card with a different name than that spell" (Tibalt's Trickery)

**Tree:** `Post::DifferentNameThan(objects)` on the card described; "that spell" is `Bound` to the target spell the ability countered, never to the cards milled just before it (a milled card is in a graveyard, not on the stack)

**Status:** settled (CR 201.2c): the object has at least one name and shares no name with the other objects, even if some of them have no name; an object with no name has no different name than anything. So a face-down or nameless card is never found, and "a different name" is not `Non` of `SameNameAs` (which a nameless card would pass). The countered spell is read with the characteristics it had on the stack (CR 608.2h), which the MDFC ruling relies on: a back face countered matches no card's front face in the library. Tagged `otag:unique-cr-reference` for CR 201.2c, so coverage leaves the card out. Light-Paws's "with a different name than each Aura you control" is the same post over a set, which the rule covers too; that card still breaks elsewhere
