# [blocked-despite-landwalk]

**Text:** "Creatures with plainswalk can be blocked as though they didn't have plainswalk." (Great Wall, Lord Magnus; the same for islandwalk, forestwalk, mountainwalk and swampwalk: Gosta Dirk, Undertow, Deadfall, Crevasse, Quagmire, Ur-Drago)

**Tree:** `Restrict { what: <creatures with the keyword>, rule: Restriction::BlockedDespite("plainswalk") }`, beside `AttacksDespiteDefender`: the named keyword's evasion doesn't apply to blocks, and the creatures keep the keyword

**Status:** settled (b112): landwalk is an evasion ability (CR 702.14b) whose only effect is the block restriction of CR 702.14c, so "as though they didn't have" it lifts that restriction and nothing else (the creature still has it for "creatures with islandwalk"). Read only for a one-word "<type>walk" keyword; "nonbasic landwalk" and other two-word landwalks aren't in the corpus's lines. Near miss (unit test `blocked_as_though_without_landwalk`): "… as though they didn't have flying" is not read
