# [kicked-it]

**Text:** "If this spell was kicked, it has split second", "If ~ was kicked, it enters with five +1/+1 counters on it", "Damage can't be prevented this turn. If this spell was kicked, it deals 5 damage …"

**Tree:** `SelfRef` for the first bare "it" after `Condition::WasKicked`, in a static, and in a spell where nothing before the "if" names an object

**Status:** settled: "this spell" and "~" are the card, which `WasKicked` names and holds no object for, so the referent rule saw no noun before the "it". Molten Disaster, Grunn, the Lonely King, Unstable Footing

Amended b133: and in a triggered ability whose trigger names no object, after an intervening `WasKicked` or `Not(WasKicked)`: "At the beginning of the end step, if this creature wasn't kicked, sacrifice it" (Skizzik). Before b133 Skizzik's condition was `Past(Not(Is { SelfRef, State(Kicked) }))` and its "it" bound to that `SelfRef`; with the condition the card's own `Not(WasKicked)` ([was-not-past]) the card is the same referent, named here. A trigger with an object ("When this creature enters, if it was kicked, it …") keeps the referent rule.
