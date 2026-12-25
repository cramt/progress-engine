# [also-is-color]

**Text:** "Enchanted creature gets -1/-1 and is a black Zombie in addition to its other colors and types." (Ghoulflesh); "Equipped creature gets +2/+2, has flying, and is a white Angel in addition to its other colors and types." (Angelic Armaments); Blade of the Oni, Deep Freeze

**Tree:** `Static::AlsoIs { what, types: Listed([Color(Black), Subtype("zombie")]) }`: each adjective in a static `AlsoIs` is added, a type to its types and a color to its colors

**Status:** settled (b130): CR 105.3, a new color replaces the old "unless the effect said the object became that color "in addition" to its other colors", and "its other colors and types" says it of both. The effect form already reads the same words as `IsNow { keeps: OtherColorsAndTypes }` (Rise from the Grave); the static form had no color, so these four didn't parse. A color in `AlsoIs` is read only with "its other colors and types" (and the renderer says that phrase whenever one is there): "is a black Zombie in addition to its other types" would make it black alone (CR 105.3), which `AlsoIs` can't hold, and is refused. 4 corpus abilities gained at b130, 0 trees moved. Unread: "They're black Zombies in addition to their other colors and types" (an effect with "they're", 2 lines, plus "They're Zombies/artifacts in addition to their other types", 2 lines).
