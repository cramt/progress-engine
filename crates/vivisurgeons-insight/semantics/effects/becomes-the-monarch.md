# [becomes-the-monarch]

**Text:** "When ~ enters, target opponent becomes the monarch." (Garland, Royal Kidnapper), "Target player becomes the monarch." (Denethor, Stone Seer; Éomer, King of Rohan), "if there is no monarch, target opponent becomes the monarch" (M'Baku), "if there is no monarch, that player becomes the monarch" (Starscream, Power Hungry)

**Tree:** `Designation { who, what: Monarch }`, `who` the named player

**Status:** settled (b143): CR 726.1, "The monarch is a designation a player can have"; any player can be made the monarch, so the player is a field of the effect (4aae785a made `Effect::Designation(String)` into `Designation { who, what: PlayerDesignation }`, representation only, 122 trees), and "you become the monarch" is `who: You` through its own arm. Only a player phrase as subject: "target creature becomes the monarch" stays unread (near miss in `round_b143`). +5 abilities. Unread beside it: Jared Carthalion's "You can't become the monarch this turn" (a player rule), Garland's "for as long as they're the monarch" (a duration of a condition), Knights of the Black Rose's "if you were the monarch as the turn began".
