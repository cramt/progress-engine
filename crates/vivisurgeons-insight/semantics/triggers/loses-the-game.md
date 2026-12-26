# [loses-the-game]

**Text:** "Whenever a player loses the game, put five +1/+1 counters on this creature." (Blood Tyrant; Elbrus, Withengar Unbound), "When enchanted player loses the game, …" (Curse of Vengeance), "When the chosen player loses the game, you win the game." (Zenos yae Galvus's Burning Chains), "… and whenever an opponent loses the game, …" (Share the Spoils)

**Tree:** `When(LosesGame(<player>))`

**Status:** settled (b143): a player event beside `BecomesMonarch`, in the player-verb list of `triggers.rs`, for any of the ways a player loses (CR 104.3), conceding included. The effect "<player> loses the game" was already `LoseGame`; this is the event. Only a player subject: "Whenever a creature loses the game" stays unread (near miss in `round_b143`). +5 abilities. Unread beside it: Sengir, the Dark Baron ("Whenever another player loses the game": "another player" as a trigger subject) and Ramses, Assassin Lord ("if they were attacked this turn by an Assassin you controlled").
