# [no-loss-at-zero-life]

**Text:** "You don't lose the game for having 0 or less life." (Phyrexian Unlife, Lich, Transcendence, Pact Weapon)

**Tree:** `PlayerRestrict { who, rules: [NoLossForZeroLife] }`, rendered "don't lose the game for having 0 or less life"

**Status:** settled: only the state-based action of CR 704.5a ("If a player has 0 or less life, that player loses the game") does nothing to that player, so it is its own rule and not `CantLoseGame`: poison, an empty library or "you lose the game" still end the game for them (CR 104.3). 7 corpus abilities (b44); Marina Vendrell's Grimoire's "You have no maximum hand size and don't lose …" is not read yet
