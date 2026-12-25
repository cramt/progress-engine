# [any-player-controls]

**Text:** "This creature gets +1/+0 as long as any player controls a black permanent." (Knight of Grace; Knight of Malice's white)

**Tree:** `Condition::PlayerControls(APlayer, objects)`, the same condition as "a player controls" (Sothera's `ControlsNone(APlayer, …)` is the negated form). Named rewrite `syn::any_player`: "any player" and "a player" before "controls" say one condition, so the round trip accepts either.

**Status:** settled (b132). Knight of Grace's ruling: it "only gets +1/+0 if any player controls a black permanent, no matter how many black permanents players control", so the condition is that at least one player controls one, which is what `PlayerControls(APlayer, One …)` holds; it is no per-player count. As [unless-any-player] has it, `APlayer` with "any" is some player, not each. Near miss in `any_player_controls_is_a_player`: "any opponent controls" is not read (no card says it; red when the arm takes "opponent"). Unread: "if any player pays" as a condition (Rhystic Scrying), a leading "Unless any player pays {2}," (Rhystic Tutor).
