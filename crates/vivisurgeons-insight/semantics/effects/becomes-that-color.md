# [becomes-that-color]

**Text:** "When this artifact enters, draw a card, then choose a color. This artifact becomes the chosen color." (Puca's Eye), "{1}: Add one mana of any color. This creature becomes that color until end of turn." (Foraging Wickermaw)

**Tree:** `Becomes { types: [ColorFrom(Palette::Chosen)] }` and `ColorFrom(Palette::That)`, the palettes "of the chosen color" and "that color" already name elsewhere, as [color-of-choice]'s "becomes the color of your choice" is `ColorFrom(ChoiceOf(You))`.

**Status:** settled (b137): the object's new color is the one color the earlier clause chose or named, and it replaces its old colors, as any "becomes <color>" does (CR 105.3: "Some effects can change an object's color or give a color to a colorless object. If an effect gives an object a new color, the new color replaces all previous colors the object had (unless the effect said the object became that color "in addition" to its other colors)."). Only one color: "becomes the chosen colors" is refused (near miss in `round_b137::becomes_the_chosen_color`). +2 abilities.
