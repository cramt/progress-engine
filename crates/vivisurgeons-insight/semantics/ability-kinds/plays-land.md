# [plays-land]

**Text:** "Whenever you play a land from exile or cast a spell from exile" (Pia Nalaar, Consul of Revival, Gwen Stacy, Urianger Augurelt, Rocco), "When you play another land" (City of Traitors), "an opponent plays a nonbasic land" (Hidden Herd), "you play a legendary land" (Shanid)

**Tree:** `Event::PlaysLand { who, what }`, `what` a land: `One` or `Another` of filters that are each a land, with the zone it was played from as `Post::CastFrom(zone)`, as a spell's

**Status:** settled (b58): CR 305.1, playing a land moves it from the zone it was in onto the battlefield, so "from exile" says where it was, as "cast a spell from exile" does (CR 601.2a). "another land" is a land other than this one: City of Traitors' ruling, it "does not trigger on itself being played". Only lands: "an opponent plays an artifact" is not a land drop and is not read here
