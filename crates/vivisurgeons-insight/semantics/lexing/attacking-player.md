# [attacking-player]

**Text:** "Whenever a player attacks one of your opponents, that attacking player creates a tapped 2/1 … Inkling creature token with flying that's attacking that opponent"

**Tree:** `Player::AttackingPlayer`; the token's "attacking that opponent" is `Recipient::Player(Player::That)`, the attacked player, a player and no object (also Stampede Surfer's "for each opponent, … attacking that opponent")

**Status:** settled: the trigger names two players, the attacker and the attacked; "that attacking player" is the one who attacked (CR 508.1), so the token is created under their control (Combat Calligrapher, Ellie's Distract the Horde). "a tapped … token … that's attacking" and "that's tapped and attacking" are one token (`syn::tapped_first`). Once the attacking player is a subject, a later "their", "they" or "the player" is that player too, not `That` (b30): Curse of Inertia's "target permanent of their choice" is `ChosenBy(AttackingPlayer)`, Curse of Chaos's "If the player does, they draw a card" draws for the attacker
