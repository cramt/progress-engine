# [player-taps]

**Text:** "that player untaps a land they control" (Hokori, Dust Drinker, Rising Waters), "that player taps an untapped artifact, creature, or land they control for each fade counter on this artifact" (Tangle Wire), "Target player untaps all basic lands they control" (Early Harvest), "Each opponent attacking that player untaps all nonland permanents they control" (Curse of Bounty)

**Tree:** a player other than you who taps or untaps is `Performed { by, effect: Tap

**Status:** Untap }`, as they would sacrifice or exile; "they control" inside is the performer's (`Controller(That)`) | settled (b67): CR 701.26a, to tap a permanent is to turn it sideways, and the player who does it chooses which of their permanents ("a land they control"), so the player is the effect's performer, not the controller of an ability. "You tap"/"you untap" stays the bare effect. 5 corpus abilities; Sands of Time ("simultaneously untaps … and taps …") and Power Sink ("tap all lands with mana abilities they control and lose all unspent mana") break elsewhere

---

**Text:** "Whenever you tap an untapped creature an opponent controls" (Hylda of the Icy Crown, Icewrought Sentry, Solitary Sanctuary), "Whenever you tap one or more untapped creatures your opponents control" (Sharae of Numbing Depths)

**Tree:** `Event::Taps { who, what }`, the objects as said ("untapped" kept in the filter)

**Status:** settled (b77): the player is the one who taps (CR 701.26a), so the event is not `BecomesTapped`, which any tapping triggers: the rulings on Hylda and Icewrought Sentry say it "will trigger only when an effect instructs you to tap an opponent's creature", not when an opponent taps their own because of your ability. "Tap … for mana" stays `TapsForMana` (near-miss test)
