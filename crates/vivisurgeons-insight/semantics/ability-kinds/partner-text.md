# [partner-text]

**Text:** "Partner—Survivors (You can have two commanders if both have this ability.)" (Ellie, Brick Master), "Partner—Character select" (Leonardo, the Balance), "Partner—Father & son" (Kratos, Stoic Father), "Partner—Friends forever" (Cecily, Haunted Mage)

**Tree:** `Keyword { name: "partner", param: Some(PartnerText(<one of four>)) }`, `PartnerText` a closed enum of the four texts CR 702.124i names (CharacterSelect, FatherAndSon, FriendsForever, Survivors); "Partner" before a dash is never an ability word label

**Status:** settled (b103): CR 702.124i, "'Partner—[text]' means 'You may designate two legendary cards as your commander rather than one if each of them has the same 'partner—[text]' ability'", and lists the four. One keyword ability, so not `Labelled`: the 7 "Partner—Friends forever" trees were `Labelled { label: "partner", ability: Keywords([friends forever]) }`, an ability word (no rules meaning) over a keyword of its own, and move to this shape. 12 abilities newly read (Character select 6, Survivors 4, Father & son 2). Near miss in unit test `prototype_partner_and_for_mirrodin`: "Partner—Best friends" names none of the four and is refused.
