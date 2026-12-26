# [has-a-counter]

**Text:** "As long as this creature has a counter on it, it can attack as though it didn't have defender." (Demon Wall), "If it has a counter on it, it also gains flying and lifelink until end of turn." (Revelation of Power)

**Tree:** `HasCounter { what, kind: None }`, the node "has counters on it" already makes; rendered either way by `syn::a_counter`, as "has a loyalty counter on it" and "has one or more loyalty counters on it" already are.

**Status:** settled (b137): having a counter of any kind on it is having one or more counters on it (CR 122.1: "A counter is a marker placed on an object or player that modifies its characteristics and/or interacts with a rule, ability, or effect"; no kind is named, so any counter counts). Present tense only; the past "had a counter on it" is its own arm. Only "on it": near miss in `round_b137::a_counter_on_it_is_a_counter_of_any_kind` ("on target creature" is refused). +2 abilities. Unread: Kosei, Penitent Warlord ("is enchanted, equipped, and has a counter on it", a three-way condition).
