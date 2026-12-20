# [cant-play-lands]

**Text:** "Players can't play lands." (Worms of the Earth)

**Tree:** `PlayerRestrict { who: Each, rules: [CantPlayLands(lands)] }`

**Status:** settled (CR 116.2a, 305.1, 305.2): playing a land is a special action, and this forbids that action only. A land put onto the battlefield by a spell or ability is no land played, which Worms of the Earth's next line ("Lands can't enter the battlefield", `Restrict { CantEnterBattlefield }`) covers on its own; the two are separate rules and stay separate nodes. The objects are lands, so a modal double-faced card is said as the land it would be played as (CR 712.9)

---

**Text:** "Players can't cast spells or play lands with a name originally printed in the Arabian Nights expansion." (City in a Bottle), "You can't play lands or cast spells from your hand." (Experimental Frenzy)

**Tree:** none: unread

**Status:** open: the qualifier after the last noun is said once for both ("spells … with a name originally printed in …", "lands … from your hand"), and a rule list holds each rule's objects whole. Reading the first noun bare would forbid every spell, or every land, which neither card does, so `shared_qualifier` leaves the sentence unread until a node says the qualifier once for both
