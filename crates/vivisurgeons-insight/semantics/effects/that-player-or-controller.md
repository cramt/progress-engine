# [that-player-or-controller]

**Text:** "Then that player or that permanent's controller may pay {R}{R}. If the player does, they may copy this spell" (Chain Lightning, Chain of Plasma), "if that player or that planeswalker's controller has more life than you" (Pulse of the Forge)

**Tree:** `Player::OneOf([That, ControllerOf(target)])`, as the post "that player or that planeswalker's controller controls" already reads; a later "they", "their" or "the player" is the same `OneOf` (`IfYouDo([May { who: OneOf(..) }])`, Nicol Bolas, Planeswalker's `ChosenBy(OneOf(..))`), said back as "they"

**Status:** settled (b78): after "any target" or "target player or planeswalker" exactly one of the two exists, the player if a player was targeted, else the permanent's controller. Only a controller as the second (near-miss test with an owner). Amended b79: b78 left the later "they" `That`, a targeted player who doesn't exist when a permanent was targeted, so its controller could never copy (Chain Lightning's ruling: "the targeted player or the controller of the targeted permanent may copy it"); a "that player" said before the two are named stays `That`
