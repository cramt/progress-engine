# [cast-from-zone]

**Text:** "Whenever you cast a legendary spell from your hand", "if you haven't cast a spell from your hand this turn", "When you cast this spell from anywhere other than exile"

**Tree:** `Post::CastFrom(Hand(You))` on the spell

**Status:** settled: the zone a spell was cast from, which it left as it was cast (CR 601.2a). It read `Post::In(Hand(You))`, a spell in your hand, which no spell is: Jodah, Possibility Storm, Sunbird's Invocation, the Paradox and "from exile" triggers (49 corpus trees). It is said of the spell, not the event, as "a spell with mana value 5 or greater" is
