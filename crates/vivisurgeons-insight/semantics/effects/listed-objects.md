# [listed-objects]

**Text:** "exile up to one target artifact you control and up to one target creature you control. Then return them", "tap it and up to one target creature an opponent controls. They don't untap …", "tap ~ and all creatures named Kobolds of Kher Keep, then an opponent gains control of them"

**Tree:** `Bounds` for the references back that open the next clause

**Status:** settled: a verb said once for two or more objects names them all, and "them" is all of them; a bare `Bound` was the last alone, so Don & Leo returned only the creature, Dragon Turtle locked only the target and Rohgahh gave away only the Kobolds. Only after destroy, exile, tap and untap lists, and only the references before the clause names anything else (5 corpus trees). Also an option and its branch exiling one card each: "exile it. If you do, exile the top card of your library. … you may play one of those cards" is one of both (Flameskull). And the two objects "you both own and control X and Y" names: "exile them, then meld them" is both (Gisela, Graf Rats, Urza: the 6 meld trees)

---

**Text:** "Until end of turn, target creature gets +3/+3, up to one other target creature gets +2/+2, and up to one other target creature gets +1/+1. Those creatures gain vigilance until end of turn." (Arm the Cathars), "Tap target creature you control and target creature of an opponent's choice they control. Those creatures fight each other." (Arena, Magus of the Arena)

**Tree:** `Bounds` of every target before it, as above

**Status:** settled (b100): a plural "those <card type>s" or "those permanents" with no other words, after two or more targets in the same ability or mode, is every one of those targets that fits its noun; a bare `Bound` was the last alone, so Arm the Cathars gave vigilance to its third target only. The parser marks it (`targets_in_mode`, counted from the mode's bullet), and the resolver takes a run of effects of one verb as one group, which also restores the five cards above: the binder migration had grouped by effect, so Don & Leo, Dragon Turtle, Arena, Rohgahh and Flameskull had sat `Unresolved` (unresolved-reference 28 → 21). Near miss: "Target creature gets +2/+2 … Those creatures gain trample" names one target and stays a `Bound` of it. Corpus: a grep of the parsed lines for "those creatures/permanents/lands/artifacts" after two "target" words finds Arm the Cathars, Arena and Magus of the Arena (Maestros Confluence and Shellshock match only through their reminder text); "they"/"them" after two targets is [listed-objects]' first entry (Plague Spores' "They can't be regenerated" is already both Destroys' `no_regen`)
