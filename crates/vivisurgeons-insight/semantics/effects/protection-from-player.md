# [protection-from-player]

**Text:** "This creature has protection from the chosen player" (True-Name Nemesis), "For each opponent who does, you gain protection from that player until your next turn" (Noble Heritage)

**Tree:** `KeywordParam::Player(Chosen)` / `KeywordParam::Player(That)`: the player is a `Player`, said as every other player reference is ("that player" in a pass over opponents is `Player::That`, the pass's player, as Breach the Multiverse reads), never an `Objects` of kind `Player`, which no binder could bind (b110 left both as `Unresolved(Antecedent)`). "that player's creatures" stays objects.

**Status:** settled: CR 702.16k, "Protection from [a player]" is its own variant: protection from each object that player controls, and each object that player owns that no other player controls, whatever its characteristics (b111). Unread: Eon Frolicker ("Until your next turn, you and planeswalkers you control gain protection from that player" breaks at the end: a leading duration over a player-and-objects subject) and Guardian Archon ("Reveal the player you chose:" cost, secret choice).
