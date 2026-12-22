# [bands-with-other]

**Text:** "White legendary creatures you control have "bands with other legendary creatures."" (Cathedral of Serra and its four siblings), "Create a 1/1 green Wolf creature token named Wolves of the Hunt. It has "bands with other creatures named Wolves of the Hunt."" (Master of the Hunt)

**Tree:** `Keyword { name: "bands with other", param: Objects(<the quality, plural>) }`, a keyword with what it bands with as its objects, as protection's "from" and affinity's "for" hold theirs.

**Status:** settled (b116). CR 702.22c: "They may also declare that one or more attacking [quality] creatures with "bands with other [quality]" and any number of other attacking [quality] creatures are all in a band." The objects are the [quality] creatures, said in the plural; a singular "bands with other legendary creature" stays unread (near miss in `round_b116::bands_with_other`). Oracle prints the keyword in quotes, so it is a quoted `Keywords` ability, as "It has flying and "Cumulative upkeep {G}."" already is. Unread siblings: Tolaria and Shelkin Brownie ("loses all "bands with other" abilities"), which name the keyword without its quality.
