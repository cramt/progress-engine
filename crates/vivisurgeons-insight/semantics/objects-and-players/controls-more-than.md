# [controls-more-than]

**Text:** "that player chooses target player who controls more creatures than they do and is their opponent" (Oath of Druids, Oath of Lieges), "Each opponent who controls more creatures than you" (Ward of Bones)

**Tree:** `Post::ControlsMoreThan { what, than }` on the player (in a player-kind filter for a chosen target, in `Player::Who` for a subject), and `Post::OpponentOf(That)` for "and is their opponent"

**Status:** settled (b99): a player qualified by a count of what they control, compared with another player's count of the same objects, checked when the post is checked (for a target, as it is chosen and again on resolution, CR 608.2b). "They" in "than they do" and "their" in "and is their opponent" are the player the sentence's subject named, the one choosing: `Player::That` after "that player chooses". "Than you" and "than you do" are one comparison (the renderer accepts both, `syn::you_do`). Near miss: "and is your opponent" is not read. Ward of Bones' "The same is true for artifacts and enchantments" is refused: it changes the counted kind with the spells (each opponent who controls more artifacts than you can't cast artifact spells), which `Static::SameFor`, the same static for more objects, can't say, so Ward of Bones stays unparsed rather than reading the creature count for every kind. Unread siblings (break elsewhere, from a grep of the unparsed lines for "who controls more"): Ward of Bones' "can't play lands" line (no player rule for playing lands), Keeper of the Beasts ("as you activate this ability"), Spiteful Repossession (damage to each opponent who …), Boreas Charger ("choose an opponent who …"), Cartographer's Hawk ("deals combat damage to a player who …"), Damping Engine ("more permanents than each other player"). "Who has more <life | cards in hand | cards in their graveyard | opponents> than you/they (do)" is `Post::HasMoreThan { what, than }`, `Condition::HasMore` said of the player the post is on (b99: Oath of Scholars, Consuming Tide's "for each opponent who has more cards in their hand than you"); "cards in their hand" and "cards in hand" are one holding (`syn::own`). Near miss: "more artifacts" is no holding, not read; "more poison counters" became one in b107 ([player-has-counters]). Unread: Oath of Mages reads its filter but breaks at the period after "deal 1 damage to the second player" (the target; no rewrite for "the second player" yet); Oath of Ghouls' "whose graveyard has fewer creature cards in it than their graveyard does" is another post.

---

**Text:** "the number of opponents who control more creatures than you" (Heidegger, Shinra Executive), "the number of opponents who control more lands than you" (Priest of the Blessed Graf), "the number of players who control more lands than you" (Oreskos Explorer)

**Tree:** `Post::ControlsMoreThan { what, than: You }` on the plural players, in `CountOf`

**Status:** settled (b100): the plural is the same post, said with "control" after a plural subject (the renderer picks the verb's number, as `WhoControls` does). Oreskos Explorer's "players" counts you too, and you never control more lands than you, so the count is of opponents in effect; the tree keeps "players" as printed. Near miss: "than each other player" is not read (the comparison is with you or the player choosing). Unread: Wojek Investigator's "investigate once for each opponent who has more cards in hand than you" breaks at "once"; Keeper of the Flame and Keeper of the Light ("as you activate this ability"); Namor, Atlantean King ("attacks a player who has more life than you")

---

**Text:** "draw a card for each opponent who controls fewer creatures than you" (Voice of Many), "III — Draw two cards for each opponent who controls fewer creatures than you" (Birth of the Imperium)

**Tree:** `Post::ControlsFewerThan { what, than }`, the mirror of `ControlsMoreThan`

**Status:** settled (b100): fewer objects of the filter than `than` controls, checked as the post is (here as the loop's set is fixed at the start, CR 608.2h's "for each"); "than you"/"than they do" as the first entry. A separate post, not a field, so no `ControlsMoreThan` tree moved. Near miss: "controls less creatures" is not read. Birth of the Imperium's chapter I ("for each opponent you have") still fails, so the card stays unparsed
