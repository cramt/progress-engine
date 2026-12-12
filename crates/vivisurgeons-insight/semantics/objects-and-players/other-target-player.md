# [other-target-player]

**Text:** "Whenever a player casts their first spell each turn, choose another target player. ~ deals damage equal to that spell's mana value to the chosen player." (The Lord of Pain)

**Tree:** `Target { n: N(1), up_to: false }` with `alts: [[OtherThanPlayer(That)]]` and `kind: Some(Player)`: a target player other than the player who cast the spell; not `OtherTarget { than: Source }`

**Status:** settled (b101): "another" said of a player in an ability triggered by a player other than you casting a spell is other than that player. The source is a permanent and never a player, so `than: Source` excluded nothing and let the caster be chosen. The ruling: "The Lord of Pain's last ability must target a player other than the one who cast the spell that caused the ability to trigger. That means that if it's just you and one other player in the game, you'll have to target yourself." Read in parse/mod.rs `other_than_that_player`, beside Grenzo's Ruffians' damaged player ([other-than-named-before]). Only `Casts` by a player other than you and an "another target player/opponent" with no other words: "another target creature" after the same trigger keeps `than: Source`. Corpus at b101: The Lord of Pain is the only "another target player" (grep of the baseline snapshot for an `OtherTarget` of kind Player or Opponent: 1 line).

Unread siblings (grep of baseline.snap.unparsed for "another/other target player/opponent", 5 lines, all unparsed): Biomantic Mastery, Cruel Entertainment, Cultural Exchange and Cybernetica Datasmith say "another target player" after "target player", which is other than that earlier target ([other-target]'s `EarlierTargets`, once the player phrase parses); Splinter, Aging Champion's "you and another target player" is other than you.
