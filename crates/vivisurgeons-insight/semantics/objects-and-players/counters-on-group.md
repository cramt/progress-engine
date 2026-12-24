# [counters-on-group]

**Text:** "~'s power is equal to the number of +1/+1 counters on lands you control" (Toph, the Blind Bandit; Fungal Behemoth's "on creatures you control"), "for each loyalty counter on planeswalkers you control" (Bioessence Hydra), "costs {1} less to activate for each +1/+1 counter on creatures you control" (Deepwood Denizen), "+1/+1 for each +1/+1 counter on other creatures you control" (Gleam of Authority), "the number of counters on permanents you control" (Hydra Trainer)

**Tree:** counters as objects, `Objects { kind: Counter(..), posts: [On(<group>)] }`, the shape "counters on it" already has, with a `Quant::Plural` group where the pronoun was

**Status:** settled: the count is every such counter on every object of the group, summed (CR 122.1, "A counter is a marker placed on an object or player": counters on a group are those placed on each of its objects). The arm takes "on" and a plural group only after a counter noun (`post`'s caller admits `On` for counters alone); a single object that is no pronoun ("on target creature") is refused (`round_b122::counters_on_a_group`, failing when the plural check is dropped). Rumbling Ruin's "count the number of +1/+1 counters on creatures you control" still breaks at "count"

---

**Text (b124):** "the number of counters among creatures you control" (Maester Seymour, Ferrafor, Young Yew, Dimension X Pizzasaur, Kate Stewart), "there are four or more lore counters among Sagas you control" (Tom Bombadil, Backstreet Bruiser), "for each +1/+1 counter among other creatures you control" (Ascendant Acolyte, Chong and Lily, Moira Brown's Guide)

**Tree:** the same `Objects { kind: Counter(..), posts: [On(<plural group>)] }` as "counters on"

**Status:** settled (b124): "among" a group names the same counters, each object's summed (CR 122.1); the word changes nothing, so it is the named rewrite `syn::counters_among` ("on" or "among" before a plural group). The arm takes "among" only before a `Quant::Plural` group, after a counter noun (the caller's filter), so "distribute … counters among one or two target creatures" stays the distribution's targets. Near miss in `round_b124::counters_among_a_group_are_the_counters_on_it`: "among each creature you control" is refused (read as `On(Each …)` when `Each` is admitted). Unread: "different kinds of counters among" (Hundred-Battle Veteran, Perrie, the Pulverizer: a count of kinds, not counters), Lux Artillery (breaks at "thirty"), Vault 12 ("rad counters among players"), Jace, Reality Sculptor (breaks earlier, at "all but the bottom card").
