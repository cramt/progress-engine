# [any-type-spent]

**Text:** "and mana of any type can be spent to cast that spell"

**Tree:** `SpendAsAnyType`, as an effect or a static

**Status:** settled: CR 609.4b names "mana of any type can be spent" with "as though it were mana of any type"; `syn::any_type_spent`

---

**Text:** "You can spend mana of any type to cast creature spells" (Vizier of the Menagerie)

**Tree:** `Static::SpendAsAnyType(uses)`, the same static as "You may spend mana as though it were mana of any type to cast …"

**Status:** settled (b122): CR 609.4b treats "as though it were mana of any type" and "mana of any type can be spent" as one permission, which only changes how a cost may be paid, and "you can spend mana of any type" says that permission in a third way. Named rewrite `syn::any_type_permission`, the three spellings of the static. The arm is the literal phrase; test `round_b122::you_can_spend_mana_of_any_type`
