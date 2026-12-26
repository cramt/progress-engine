# [dies-under-your-control]

**Text:** "Target creature gets +1/-1 until end of turn. When it dies under your control this turn, draw two cards." (Desperate Measures)

**Tree:** `During { ThisTurn, [DelayedWhen { event: Dies(Objects { quant: Bound(0) /* target */, posts: [Controller(You)] }), then }] }`

**Status:** settled (b141): the referent dies while you control it, the look back of a leaves-the-battlefield trigger (CR 603.10a), as [died-under] reads "a creature died under your control". The rulings: "As long as you control it, you will get to draw two cards when the target creature goes to the graveyard … If the creature is no longer a creature at the time it goes to the graveyard, you will still draw two cards if you controlled it at that time." Only after a reference ("it", "that creature"): a described creature says "a creature you control dies", so "Whenever a creature dies under your control" stays unread (near miss in `round_b141::it_dies_under_your_control_is_the_referent_you_controlled_as_it_died`, which fails when any subject is taken). The only such line in the corpus. +1 ability.
