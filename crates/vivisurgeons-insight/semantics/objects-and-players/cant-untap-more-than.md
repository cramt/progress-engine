# [cant-untap-more-than]

**Text:** "Players can't untap more than one nonbasic land during their untap steps" (Winter Moon), "You can't untap more than one land during your untap step" (Mungha Wurm), "As long as this artifact is untapped, players can't untap more than two permanents during their untap steps" (Static Orb)

**Tree:** `PlayerRestrict { who, rules: [CantUntapMoreThan { n, what }] }`; the step is always the restricted player's own untap step, so "their untap steps" and "your untap step" are one node, and any other step is refused

**Status:** settled: CR 502.3 has the active player determine which permanents they control untap, then untap them; the rule caps how many of the described permanents they may pick, and the rest untap as usual (Static Orb's ruling: two of them together still let two permanents untap, not four). Winter Moon, Winter Orb, Static Orb, Smoke, Stoic Angel, Damping Field, Imi Statue, Mungha Wurm, Dovin Baan's emblem (9 corpus abilities, b61)
