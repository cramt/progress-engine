# [activated-this-turn]

**Text:** "if you've activated a loyalty ability this turn" (Kiora of Salt and Sand)

**Tree:** `Condition::DidThisTurn(Activates { who, what })`, the event "Whenever you activate a loyalty ability" (Ajani Unrelenting) already triggers on, with `what` an ability (`kind: Ability`); rendered back "you've activated …" / "you activated …" as [sacrificed-this-turn] says its verb.

**Status:** settled (b145): the player activated at least one such ability at some point this turn (CR 602.2: activating is putting it on the stack and paying for it), whether or not it has resolved. Only an object that is an ability is read: "you've activated an artifact" is refused. Unread: Elvish Refueler's "as long as you haven't activated an exhaust ability this turn, you may activate exhaust abilities as though they haven't been activated" (the negation and the permission after it).
