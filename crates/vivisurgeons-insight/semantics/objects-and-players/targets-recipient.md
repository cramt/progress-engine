# [targets-recipient]

**Text:** "Counter target spell or ability that targets you or a creature you control" (Siren Stormtamer), "a spell that targets you"

**Tree:** `Post::TargetsRecipient(Or([Player(You), Objects(…)]))`, or `Player(You)` alone; `Post::Targets` stays for objects only

**Status:** settled: a target may be a player (CR 115.1), so what the spell targets is a recipient, as damage's is
