# [vote]

**Text:** "Starting with you, each player votes for carnage or homage. If carnage gets more votes, …. If homage gets more votes or the vote is tied, …"

**Tree:** `StartingWith { You, [Performed { Each, Vote(["carnage", "homage"]) }] }`, then `If { GetsMoreVotes("carnage") }` and `If { Or([GetsMoreVotes("homage"), VoteTied]) }`

**Status:** settled: CR 701.38a, each player in turn from the named one chooses one choice; CR 701.38b, the words have no rules meaning, so they are kept as words. Only a vote between two words is read; a vote for objects ("votes for a creature you don't control") and a trailing "… for each X vote" are not yet. A leading "For each evidence vote, investigate." is `Repeat { times: Votes("evidence") }`, once per vote; "For each bribery vote, create a Treasure token" (Tivit) is one creation of that many, `Create { n: Votes("bribery") }` ([for-each-is-the-amount], b81)
