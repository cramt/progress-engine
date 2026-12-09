# [no-more-than-declared]

**Text:** "No more than one creature can attack each combat." / "… can block each combat." (Silent Arbiter, Dueling Grounds, Caverns of Despair), "No more than two creatures can attack you each combat." (Crawlspace), "No more than one creature can attack ~ each combat." (The Eternal Wanderer)

**Tree:** `Static::AtMostDeclared { n, decl: Attackers { at } | Blockers }`; `at` is `None` for any attack, `Player(You)` for "you", `Objects(SelfRef)` for "~" / "this planeswalker" (Tomik's granted ability).

**Status:** settled (b95). The bound is on the whole declaration, not on any one creature: CR 508.1c and 509.1b check the restrictions in force and make a declaration that disobeys one illegal, and only a declaration with more than `n` creatures (attacking `at`, when given) disobeys this one. So it is its own static, not a `Restriction` under `Static::Restrict`, which says what one object can't do. Crawlspace's ruling: "Your opponents can still attack planeswalkers you control with any number of creatures each combat", so creatures attacking anything but `at` are not counted. "As long as ~ is tapped" (Mirri) wraps it in `AsLongAs`. The subject must be "creature"/"creatures"; "No more than one land can attack" is refused.
