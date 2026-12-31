# [twice-said-duration]

**Text:** "this creature has base power and toughness 4/2 until end of turn and gains first strike until end of turn" (Battlegate Mimic, Nightsky Mimic, Shorecrasher Mimic, Woodlurker Mimic); "this creature has base power and toughness 3/3 until end of turn and can't be blocked this turn" (Riverfall Mimic)

**Tree:** one `Becomes { pt, gains, dur }`, the same tree as "has base power and toughness 5/5 and gains trample until end of turn" (Creeperhulk): one subject and one duration for both halves. Named rewrite [twice-said-duration]: the round trip accepts the duration said after the size and again after the keywords. The two durations must be the same; "4/2 until end of turn and gains first strike this turn" is refused. A rule after the size ("and can't be blocked this turn") is a `Restrict` with its own duration, as after a bonus ([modify-then-restrict])

**Status:** settled (b154): CR 613.4b sets the base size in layer 7b and CR 613.1f adds the keywords in layer 6; one effect with one duration does both, so saying the duration twice adds nothing
