# [double-its-power]

**Text:** "Whenever this creature attacks, double its power until end of turn" (Overclocked Electromancer, War-Trained Slasher), "Whenever equipped creature attacks, double its power until end of turn" (Two-Handed Axe), "Whenever ~ attacks alone, double its power and toughness until end of turn" (Grunn), "Choose target creature you control. Until end of turn, double its power and toughness and it gains trample" (World War Hulk)

**Tree:** `Effect::Double { stats, of, dur }`, as "double target creature's power" and "double the power of …" already read; "its" is a reference the resolver binds (the trigger's creature `Bound(0)` or `SelfRef`, World War Hulk's chosen target). Rendered "its" through `possessive_of`.

**Status:** settled (b111): CR 701.10b, doubling a creature's power gives it +X/+0 where X is its power as the ability resolves, so the node is fixed at resolution and lasts for `dur`. Unread: "double target creature's power X times" (Exponential Growth), Neyith of the Dire Hunt (breaks before the double), "double its controller's life total" (CR 701.10d, a player).
