# [who-doesnt]

**Text:** "II — Each player may discard a card. Each player who doesn't loses 3 life." (The Death of Gwen Stacy), "each opponent may sacrifice a nontoken creature of their choice. Each opponent who doesn't loses 2 life for each instant and sorcery card in your graveyard." (Fandaniel, Telophoroi Ascian)

**Tree:** `Player::Who { who, posts: [Post::WhoDoesnt] }` as the subject (`LoseLife { who: Who { who: Each, posts: [WhoDoesnt] }, .. }`), as "Each opponent who can't loses 3 life" is `Who { who: EachOpponent, posts: [WhoCant] }`; "For each opponent who doesn't, …" stays `ForEach` over players with `Post::WhoDoesnt` ([who-does]). One post, `Post::WhoDoesnt`, says it in both the subject and the set form

**Status:** settled (b128): those of the players who did not do what the `May` just before offered them. Fandaniel's ruling: "each opponent in turn order does the same. Then each of the chosen creatures are sacrificed simultaneously. Finally, each opponent who didn't sacrifice a creature this way loses 2 life …". Read in `parse/objects.rs`'s player arms only where the subject's own verb follows (a word ending in "s", not "has", "is" or "was"): "Each opponent who doesn't control an Elf loses 1 life" (Thornbow Archer) is a condition of its own and is refused. Near miss in `round_b128::each_player_who_doesnt_is_who_left_the_may_undone`; it does not parse with the verb check dropped either (the "control" breaks it), so it pins the reading, not the guard: no corpus line tells them apart by parsing. 2 abilities. Unread: Wernog, Rider's Chaplain reads this sentence but breaks at its last, "You investigate X times"; Thornbow Archer, Nicol Bolas, Dragon-God and Outpace Oblivion's "who doesn't control/have" are conditions, left for a `Post` with a condition.

---

**Text:** as above, and "Each opponent who can't loses 3 life"

**Tree:** `Player::Who { who, posts: [WhoDoesnt | WhoCant] }`

**Status:** settled (b129): b128 added `Player::WhoDoesnt(Box<Player>)` beside an older `Player::WhoCant(Box<Player>)`, and both said again what `Player::Who` with the matching post already says (a second encoding, b128 review). Both variants are gone; 7 trees moved by representation only (5 who-can't, 2 who-doesn't), proved by rewriting the baseline snapshot and comparing byte for byte.
