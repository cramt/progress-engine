# [nonattacking]

**Text:** "Untap target nonattacking creature." (Alarum), "Target nonattacking, nonblocking creature gets +0/+2 until end of turn." (Unlikely Alliance), "Target player gains control of up to three target nonattacking creatures until end of turn. Untap those creatures." (Domineering Will), "another target nonattacking creature you control" (Spider-Man, To the Rescue), "Target nonattacking creature gains reach and deathtouch" (Ruthless Instincts)

**Tree:** `Adj::State(State::Nonattacking)` and `Adj::State(State::Nonblocking)`, beside `State::Nontoken`, rendered back with a comma between two of them as the other "non" adjectives are. Domineering Will's "those creatures" is `Bound(0)`, the one plural target: [listed-objects]'s "two or more targets" before a plural "those" counts only targets that are objects, so a "target player" before them is not one.

**Status:** settled (b152): a creature that isn't an attacking creature, which a creature is from its declaration until it is removed from combat or combat ends (CR 508.1k), or isn't a blocking one (CR 509.1g). A word for the state, as "nontoken" is, not the type-word `Adj::Non`, which names a type or subtype. Enlist's reminder text, "tap a nonattacking creature you control", was already read by the keyword and is unchanged.
