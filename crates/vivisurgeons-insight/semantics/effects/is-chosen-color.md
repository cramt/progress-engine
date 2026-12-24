# [is-chosen-color]

**Text:** "This creature is the chosen color." (Alloy Golem), "Enchanted land is the chosen color." (Shimmerwilds Growth), "All nonland permanents are the chosen color." (Shifting Sky)

**Tree:** `Static::Is { what, types: TypeSet::ChosenColor }`, beside `TypeSet::Chosen` ("the chosen type"); the color is the one the card's "choose a color" named, as `Palette::Chosen` is

**Status:** settled (b121): a new color replaces all the object's previous colors unless the effect says "in addition" (CR 105.3), so this is `Is`, not `AlsoIs`. "is the chosen color in addition to its other colors" is refused (near miss in `round_b121::is_the_chosen_color`; a literal phrase, so there is no wider filter to widen). Unread: Clara Oswald, Faceless One and The Prismatic Piper, whose "~ is the chosen color" follows "choose a color before the game begins", which breaks first.
