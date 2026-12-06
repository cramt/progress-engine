# [grant-outside-loop]

**Text:** "{5}{G}: Until end of turn, other Elves you control gain vigilance and get +1/+1 for each +1/+1 counter on ~" (Haldir, Lórien Lieutenant), "Domain — Until end of turn, creatures you control gain trample and get +1/+1 for each basic land type among lands you control" (Tromp the Domains)

**Tree:** the keyword grant is a `Modify { pt: None, gains }` of its own before the loop, and the loop (`ForEach`, or domain's `Repeat`) holds the bare pump, `Modify { pt, gains: [] }` of the same objects for as long; the list pass `ast::grant_outside_loop` makes it at the top of an ability's effects and inside a `During`. Said back as one subject, "gain <keywords> and get <pt> for each …"

**Status:** settled (b80): "for each" counts the bonus, not the keyword: with no counter on Haldir (or no basic land type) the Elves still gain vigilance, where a loop around both granted it only when something was counted. One tree moved (Haldir), one ability parsed (Tromp the Domains, refused before for this fault)
