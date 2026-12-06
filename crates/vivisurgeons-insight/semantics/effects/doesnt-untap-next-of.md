# [doesnt-untap-next-of]

**Text:** "This land doesn't untap during your next untap step" (Cinder Marsh and the Mirage painlands, Arbalest Elite), "Lands you control don't untap during your next untap step" (Bontu's Last Reckoning), "… during that player's next untap step" (Misstep, Sleep), "… during target player's next untap step" (Blinding Beam)

**Tree:** `Restriction::DoesntUntapNextOf(player)`, apart from `DoesntUntapNext` ("its controller's next untap step"). A bare "their next untap step" stays unread: it names no one player

**Status:** settled (b60): the step is that player's, whoever controls the object then. Arbalest Elite's ruling: if another player controls it during your next untap step, the effect does nothing and doesn't wait for a later step; under "its controller's" it would. Bontu's ruling: the lands are the ones you control during that step, as `Plural` says. 23 corpus abilities
