# [counters-on-group]

**Text:** "~'s power is equal to the number of +1/+1 counters on lands you control" (Toph, the Blind Bandit; Fungal Behemoth's "on creatures you control"), "for each loyalty counter on planeswalkers you control" (Bioessence Hydra), "costs {1} less to activate for each +1/+1 counter on creatures you control" (Deepwood Denizen), "+1/+1 for each +1/+1 counter on other creatures you control" (Gleam of Authority), "the number of counters on permanents you control" (Hydra Trainer)

**Tree:** counters as objects, `Objects { kind: Counter(..), posts: [On(<group>)] }`, the shape "counters on it" already has, with a `Quant::Plural` group where the pronoun was

**Status:** settled: the count is every such counter on every object of the group, summed (CR 122.1, "A counter is a marker placed on an object or player": counters on a group are those placed on each of its objects). The arm takes "on" and a plural group only after a counter noun (`post`'s caller admits `On` for counters alone); a single object that is no pronoun ("on target creature") is refused (`round_b122::counters_on_a_group`, failing when the plural check is dropped). Rumbling Ruin's "count the number of +1/+1 counters on creatures you control" still breaks at "count"
