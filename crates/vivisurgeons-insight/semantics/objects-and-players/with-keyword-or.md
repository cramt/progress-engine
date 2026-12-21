# [with-keyword-or]

**Text:** "This creature can't be blocked except by creatures with flying or reach." (Signal Pest, Orchard Spirit, Spire Tracer, Canopy Cover), "You may cast spells with flash or flying from the top of your library." (Errant and Giada), "a creature you control with flash or haste" (Sonic the Hedgehog, Shadow the Hedgehog), "a card with flashback or disturb" (Phantom Carriage), "a creature card with eternalize or embalm" (Vizier of the Anointed), "target creature with trample or haste" (Minsc & Boo)

**Tree:** `Post::Either([WithKeyword(a), WithKeyword(b)])`, the existing "any one of these holds" post, beside the filter's other posts; rendered "with a or b".

**Status:** settled (b114): an object with either keyword qualifies (Signal Pest's ruling family: a creature with reach can block it, as can one with flying), and "or" between two keywords after one "with" names no second kind of object, so it is not the filter's `or` chain. Only two keyword names after one "with"; "with flying or Walls" names a second kind and is refused (near miss in `round_b114::with_keyword_or`). Unread: "Creatures without flying or islandwalk can't attack." (Stormtide Leviathan): "without" either keyword means neither, two `WithoutKeyword` posts, not read yet.
