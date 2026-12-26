# [not-dealt-damage-yet]

**Text:** "as long as it hasn't dealt damage yet" (Karakyk Guardian, Palladia-Mors, the Ruiner, Ratonhnhaké꞉ton), "as long as they haven't dealt combat damage yet" (Ruric Thar, Magecrusher)

**Tree:** `Not(DidThisGame(DealsDamage(<subject>)))`, `DealsCombatDamage` when "combat" is said.

**Status:** settled (b140): "yet" is the subject's whole history, and a permanent's history starts when it becomes that object (CR 400.7: an object that moves zones is a new object with no memory of its previous existence), so "this game" of the object is "yet"; no period node is needed beside `DidThisGame`. The renderer says "yet" for these two events and `syn::hasnt_or_havent` takes either verb, because Ruric Thar's "they" is the card itself (one object, a singular they) and the tree holds no number. The guard: "hasn't"/"haven't", "dealt", optional "combat", then "damage yet"; "hasn't been dealt damage yet" is no `DidThisGame(DealsDamage)` (near miss in `round_nine_b::hasnt_dealt_damage_yet_is_no_such_damage_this_game`, which fails when the arm takes an optional "been"). Unread: The Fallen's "each opponent and planeswalker it has dealt damage to this game" (an object post, not a condition). +4 abilities.
