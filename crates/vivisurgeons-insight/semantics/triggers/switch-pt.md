# [switch-pt]

**Text:** "Switch target creature's power and toughness until end of turn" (Twisted Image), "switch its power and toughness until end of turn" (Valakut Fireboar), "Switch each creature's power and toughness until end of turn" (Mannichi), "switch the power and toughness of each of up to two target creatures until end of turn" (Invert)

**Tree:** `SwitchPt { what, dur }`; "the power and toughness of each of …" is the same node over the targets, as "each of" adds nothing a set of targets doesn't already say

**Status:** settled: CR 613.4d, an effect that switches power and toughness applies in layer 7d, taking each value and applying it to the other; each object's own values trade places, so a set is each object in turn. The renderer says one object's possessive ("target creature's") and a set's "the power and toughness of …". 25 corpus abilities (b47)
