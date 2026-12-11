# [first-player-chose]

**Text:** "that player chooses target player who … and is their opponent. The first player may reveal cards …. If the first player does, …" (Oath of Druids, Oath of Lieges)

**Tree:** `Player::That`: the player who chose

**Status:** settled (b99), a named rewrite: "the first player" is "that player", the player who chose, not the target chosen. It is read only after "that player chooses target player" earlier in the line (`P::after_player_chose_target_player`, a function of the position), so Cruel Entertainment's "Choose target player and another target player. The first player controls the second player …", where the first player is the first target, is not read this way. The renderer says `That` with "the first player" among its spellings (`syn::that_player`).
