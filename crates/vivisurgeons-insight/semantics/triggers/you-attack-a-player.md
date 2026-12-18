# [you-attack-a-player]

**Text:** "Whenever you attack a player, create a Lander token." (Horizon Explorer), "… create a 1/1 white Glimmer enchantment creature token that's tapped and attacking that player" (Soaring Lightbringer), "… tap target creature that player controls and goad it" (Karazikar, the Eye Tyrant), Seifer, Balamb Rival, Ordruun Mentor, Echoing Assault, Long-Range Sensor; "Whenever you attack a player with one or more equipped creatures" (Akiri, Fearless Voyager; "… with power 4 or greater": Bitter Work)

**Tree:** `Event::PlayerAttacks { who: You, at: Some(APlayer) }`, as "a player attacks one of your opponents" reads, and with "with …" `AttacksWith { who: You, what, at: Some(Player(APlayer)) }`; "that player" is the attacked player (`Player::That`). "you attack" with no one named stays `YouAttack`

**Status:** settled (b113): a singular attacked player triggers once for each player attacked ([attacks-planeswalker-with], CR 603.2c). Horizon Explorer's ruling: "Horizon Explorer's last ability will trigger once for each player you attack"; Akiri's: "draw just one card per player you attack with an equipped creature". A planeswalker or battle attacked alone doesn't trigger it (Akiri's ruling). Only a player or an opponent is read after "you attack" (near miss in unit test `you_attack_a_player`: "you attack a creature" is refused)
