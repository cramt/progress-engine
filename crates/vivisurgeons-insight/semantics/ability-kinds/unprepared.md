# [unprepared]

**Text:** "Target creature becomes unprepared" (Biblioplex Tomekeeper), "It becomes unprepared" (Infinite Coursework)

**Tree:** `Effect::BecomesUnprepared(<object>)`, beside `BecomesPrepared`.

**Status:** settled (b140): CR 723.3b, "A rule or effect may cause a permanent to become "unprepared." This removes the prepared designation from that permanent"; Codie, Ravenous Codex's ruling adds that the copy of its prepare spell in exile ceases to exist, and that nothing happens to a creature that wasn't prepared. It is one effect on the object, not a state or type it takes on, so "unprepared" is never read as a type after "becomes". The guard: the objects, the verb "become", then the word "unprepared"; "Target creature is unprepared." does not parse (near miss in `round_nine_b::becoming_unprepared_removes_the_designation_and_only_after_becomes`, which fails when the arm also takes "is"). Unread: Codie's "a prepared spell", a spell cast from the copy of a prepare spell (CR 723.3d "a spell cast as a prepare spell"), not a permanent's designation ([prepared]).
