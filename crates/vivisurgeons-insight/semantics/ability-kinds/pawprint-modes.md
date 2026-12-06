# [pawprint-modes]

**Text:** "Choose up to five {P} worth of modes. You may choose the same mode more than once." then "{P} — …", "{P}{P} — …", "{P}{P}{P} — …" (the Season cycle)

**Tree:** `Ability::PawprintWorth(5)`, and each mode its own line `Ability::PawprintMode { pawprints, effect }`, as a spree mode is

**Status:** settled (b58): CR 700.2i, any number of modes whose pawprints total at most the worth, and CR 700.2d, a mode chosen again is done again in sequence. Their rulings: the modes are chosen as the spell is cast, none is allowed, and a pawprint is not a cost or a resource (unlike a spree mode's added cost). Only the worth with its "same mode more than once" sentence is read, since every Season prints it
