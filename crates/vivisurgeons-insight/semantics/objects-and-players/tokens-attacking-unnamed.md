# [tokens-attacking-unnamed]

**Text:** "tokens that are tapped and attacking" with nothing after

**Tree:** `Recipient::ControllerChooses`

**Status:** settled: CR 508.4, its controller chooses what it attacks

---

**Text:** "create a tapped and attacking 4/3 colorless Spacecraft Illusion artifact creature token with flying" (U.S.S. Stargazer, Here and There), "create a tapped and attacking 1/1 blue Faerie creature token with flying": "and attacking" right after "tapped", before the token's size

**Tree:** `Token { tapped: true, attacking: Some(ControllerChooses), .. }`, the tree of "a 4/3 … token with flying that's tapped and attacking"

**Status:** settled: CR 508.4, as the first entry; the guard is `token_named`'s "tapped" followed by "and attacking", and a token so read takes no later "that's … attacking" clause. A bare "an attacking … token" with no "tapped" is not read (the guard needs "tapped"); "a tapped and attacking token that's a copy of" is `CreateCopy`'s own arm
