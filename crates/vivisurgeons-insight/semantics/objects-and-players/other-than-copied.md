# [other-than-copied]

**Text:** "Put a +1/+1 counter on target nonlegendary creature you control. Each other creature you control becomes a copy of that creature until end of turn" (Naga Fleshcrafter)

**Tree:** the objects that become a copy are `OtherThan(<the copied object>)`, here `OtherThan(Bound(0))` the target, not `State(Other)`

**Status:** settled (b81): "other" is other than what they copy, as an "each other" after a target is other than that target ([other-than-named-before]); the ability is activated from the graveyard, so other than the source excluded nothing, and the target became a copy of itself. 1 tree. Only when the copied object was said before, as a reference: Mirrorweave's "Each other creature becomes a copy of target nonlegendary creature" says its target after, a reference can't bind forward, and the resolver's fallback is the object tested itself (every creature other than itself, none), so it keeps `State(Other)` (excluding nothing on a spell) until a target said later can be bound
