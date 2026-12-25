# [fewer-counters-on]

**Text:** "This creature has trample as long as it has two or fewer oil counters on it. Otherwise, it has hexproof." (Evolved Spinoderm), "At the beginning of your upkeep, if this creature has two or fewer judgment counters on it, put a judgment counter on it." (Faithbound Judge), "When ~ has two or fewer loyalty counters on him, transform him." (Garruk Relentless)

**Tree:** `AmountIs { n: CountOf(<counters of that kind> On(<subject>)), op: Le, value: N(n) }`, the same count as "N or more … counters on it" (`op: Ge`) bounded from above. Rendered "has N or fewer <kind> counters on it".

**Status:** settled (b136): "N or fewer" is at most N, so zero counters satisfies it as the CR's comparisons read any count. Garruk's is a state trigger (CR 603.8: "Some triggered abilities trigger when a game state … is true, rather than triggering when an event occurs"), which `Trigger::State` already is. Only counters on the subject itself ("on it"): "two or fewer oil counters on target creature" is refused (near miss in `round_b136::fewer_counters_on_it_bounds_the_count_from_above`, which parses when "on it" is widened to any object). Evolved Spinoderm's "Otherwise" is [static-otherwise]'s. 3 corpus abilities.
