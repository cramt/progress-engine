# [delayed-if-you-do]

**Text:** "that creature's controller sacrifices it at end of combat. If the player does, they create a 0/2 … Wall" (Basalt Golem)

**Tree:** `Delayed { step, then: [Sacrifice …, IfYouDo([Create …])] }`

**Status:** settled (b31): the "do" is the delayed trigger's action, so its branch is asked as that trigger resolves, inside it. Only Basalt Golem moved
