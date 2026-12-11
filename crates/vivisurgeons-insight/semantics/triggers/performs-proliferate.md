# [performs-proliferate]

**Text:** "Whenever you proliferate, draw a card." (Ezuri, Stalker of Spheres; Scheming Aspirant, Venser, Corpse Puppet, Voidwing Hybrid's "When you proliferate"), "If you would proliferate, proliferate twice instead." (Tekuthal, Inquiry Dominus)

**Tree:** `Event::Performs { who: You, action: "proliferate" }`, in a trigger and as a replacement's event; Tekuthal's instead is the `Repeat { times: N(2) }` "Proliferate twice" already reads

**Status:** settled (b98): proliferate is a keyword action (CR 701.34), as scry, surveil and investigate are, which `Performs` already holds. "When" and "whenever" are one trigger ([when-is-whenever]). A replacement watches the event "you proliferate" (CR 614.1a) and does the instead in its place, so the two proliferations replace the one; whether the second is itself replaced is CR 614.5's, not the tree's. Only "you would proliferate" is read as a replacement; "If you would scry a number of cards, …" (Eligeth, Kenessos) stays unread, its count being the event's.
