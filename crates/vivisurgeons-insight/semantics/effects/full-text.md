# [full-text]

**Text:** "As long as the top card of your graveyard is a creature card, this creature has the full text of that card and has the text "{2}: Discard a card."" (Volrath's Shapeshifter)

**Tree:** `Let { bind: [the top card of your graveyard], Static([AsLongAs { cond: Is { Introduced(0), creature card }, then: [HasFullTextOf { what: SelfRef, of: Bound(0), and_text: [Activated {2}: discard a card] }] }]) }`; the static's binder is read while the static applies, so "that card" is whichever card is on top now

**Status:** settled (CR 612.6, 613.1c, the Scryfall rulings): a text-changing effect, layer 3, not a copy effect. It changes the text representing every characteristic, the name, mana cost, color indicator, type line, power and toughness as well as the text box, so `HasFullTextOf` is one node and not a list of `Is`, `BasePt` and `HasAbility`. The quoted ability is part of the same text, kept beside that card's (the ruling), so it is `and_text` of this node rather than a `HasAbility` of its own. Layer 1 is untouched, so a copy of the creature copies its printed text and the shapeshifting static with it (the ruling); an undefined characteristic of the top card is not taken; becoming another card's text is no entering, so no enters ability triggers. Unique to one card (`otag:unique-cr-reference`), so coverage leaves it out
