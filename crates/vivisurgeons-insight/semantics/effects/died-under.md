# [died-under]

**Text:** "if a creature died under your control this turn"

**Tree:** `DidThisTurn(Dies(a creature you control))`

**Status:** settled: who controlled it as it died (CR 603.10a); `syn::died_under`

---

**Text:** "if a creature died under an opponent's control this turn" (Sidequest: Hunt the Mark)

**Tree:** `DidThisTurn(Dies(Objects { posts: [.., Controller(AnOpponent)] }))`, rendered "died under an opponent's control" or "an opponent controls … died" through `syn::died_under`.

**Status:** settled (b141): the same look back as "your control", with any opponent as the controller when it died. Only "your" and "an opponent's": "died under their control" names no player the condition has and stays unread (near miss in `round_b141::died_under_an_opponents_control_is_one_an_opponent_controlled`, which fails when "their" is taken). The only such line in the corpus. +1 ability.
