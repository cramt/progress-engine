# [you-and-have]

**Text:** "You and creatures you control have protection from the chosen card type" (Serra's Emissary), "You and Humans you control have hexproof" (Sigarda, Heron's Grace), "During your turn, you and this creature have hexproof" (Gruul Spellbreaker)

**Tree:** two statics, `YouHave(keywords)` and `Modify { what, has: the same keywords }`; the renderer says the pair as one sentence

**Status:** settled: the player has the keywords (CR 702.11b, 702.16b say what hexproof and protection mean on a player) and so does each permanent; one subject phrase, two objects of the rule, as "~ and enchanted creature each get" is two `Modify` statics (b39; 3 corpus abilities). A list of three or more is the same pair, one `Modify` per group after the `YouHave`: "You, planeswalkers you control, and other creatures you control have hexproof" (Shalai, Voice of Plenty, b66); the renderer says every group after "you" that has the same keywords. An "or" list is no such static
