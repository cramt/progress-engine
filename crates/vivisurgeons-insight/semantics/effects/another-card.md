# [another-card]

**Text:** "Void — If a nonland permanent left the battlefield this turn or a spell was warped this turn, draw another card." (Hymn of the Faller), "Draw another card if you've completed a dungeon." (Imoen, Mystic Trickster), "then draw another card if the sacrificed permanent was a commander" (Tevesh Szat, Doom of Fools)

**Tree:** `Draw { who, n: Additional(N(1)) }`, what "draw an additional card" already is. Named rewrite `syn::another_card`: "draw another card" -> "draw an additional card", said only for `Additional(N(1))`, so a plain "draw a card" never renders "another".

**Status:** settled (b137): one card more than the ability's other draw; drawing it is drawing a card (CR 121.1). Only "another card": "another two cards" is refused (near miss in `round_b137::draw_another_card_is_an_additional_card`, which reads it as one card when the arm takes a count). +3 abilities.
