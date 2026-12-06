# [spell-cast-from]

**Text:** "The first spell you cast from exile each turn has cascade", "Players can't cast spells from graveyards", "you may cast a spell … from your hand"

**Tree:** `Post::CastFrom(zone)` on every spell's filter, not `In(zone)`

**Status:** settled: a spell is a card on the stack (CR 112.1), so a zone said of one is where it was cast from, as `casts` already read it in an event; `In` said the spell was in exile (Wild-Magic Sorcerer, The Twelfth Doctor, Drannith Magistrate, Grafdigger's Cage, Rishkar's Expertise; 68 corpus trees, 5 pinned). In "you may play lands and cast spells from your graveyard" as an effect, the zone and duration said once after the last verb hold of the lands too, `In(Graveyard(You))` (or the `FromAmong`) on them, as the static's `PlayFrom` already reads it: the lands had no zone, so Yawgmoth's Will let you play lands from anywhere (Gaea's Will, Magus of the Will, Gix; Elder Brain's lands also took the "for as long as they remain exiled"); `syn::zone_said_once`
