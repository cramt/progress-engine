# [enters-from]

**Text:** "When this creature enters from your graveyard, …" (Phyrexian Dragon Engine), "Whenever this creature or another permanent enters from a graveyard" (River Kelpie), "whenever a permanent you control enters from exile" (Fire Lord Zuko)

**Tree:** `Event::PutInto { what, to: Battlefield, from }`, rendered "enters from <zone>"

**Status:** settled (b49): CR 603.6a, an enters ability triggers on an event that puts a permanent onto the battlefield, and "from <zone>" names the zone that event moved it from; that is the same event as "is put onto the battlefield from …", so no field on `Enters` (which keeps "enters" from anywhere). A bare "enters" stays `Enters`
