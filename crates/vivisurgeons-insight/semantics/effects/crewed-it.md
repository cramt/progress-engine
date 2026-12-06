# [crewed-it]

**Text:** "Whenever Adrestia attacks, if an Assassin crewed it this turn, draw a card"; "Whenever this creature crews a Vehicle, that Vehicle gains haste" (Speedway Fanatic)

**Tree:** `Condition::DidThisTurn(Event::Crews { by: an Assassin, what: it, saddle: false })`; the trigger `Event::Crews { by: SelfRef, what: a Vehicle }`

**Status:** settled (b31, amending b30): a crew event this turn, the crewer described as it was when tapped to pay the crew cost (CR 702.122a), so it counts even if that creature has since left the battlefield or stopped being an Assassin, and never one that became an Assassin after (Adrestia's rulings). b30 read it as `ThereAre` + `CrewedThisTurn`, which tests objects that exist now. "saddled" reads the same way (CR 702.171a). In the trigger, the card is said again as "this creature", so "that Vehicle" is the crewed one
