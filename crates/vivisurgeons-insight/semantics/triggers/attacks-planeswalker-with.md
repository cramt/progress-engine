# [attacks-planeswalker-with]

**Text:** "Whenever an opponent attacks a planeswalker you control with one or more creatures, ~ deals 2 damage to that player and you gain 2 life." (Oath of Kaya)

**Tree:** `Event::AttacksWith { who: AnOpponent, what: <one or more creatures>, at: Some(Recipient::Objects(<a planeswalker you control>)) }`; "that player" is the attacking opponent, `Player::That`, as in "an opponent attacks you with …".

**Status:** settled (b94). CR 508.1b: the active player "announces which player, planeswalker, or battle each of the chosen creatures is attacking", so `at` is a `Recipient` (b94, representation commit; `Post::AttackedThisTurn` already says the attacked "you or a planeswalker you control" with `Recipient`). The parser takes objects there only when every alternative of their filter is a planeswalker or a battle; "attacks a creature you control with …" is refused, since a creature can't be attacked. Chancellor still lowers only `at: None`.
