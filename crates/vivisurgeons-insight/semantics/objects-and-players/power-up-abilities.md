# [power-up-abilities]

**Text:** "Power-up abilities of other creatures you control cost {3} less to activate." (Hulk, Gamma Goliath), "whenever you activate a power-up ability" (Marvel Boy, Noh-Varr)

**Tree:** `Adj::Ability(AbilityKind::PowerUp)` on an ability, the kind beside `Equip` and `Ninjutsu`, read only before "ability"/"abilities" as the other kinds are. The "Power-up — [Cost]: [Effect]" line itself is unchanged, the keyword's prefix (near miss in unit test `power_up_abilities_are_a_kind_of_ability`).

**Status:** settled (b146): CR 702.193a, "Power-up is a keyword that adds additional rules to the activated ability that follows it", so "power-up abilities" are the activated abilities that keyword marks, a kind of activated ability as equip's are (CR 702.6a). Quinjet Technician's "Spend this mana only to activate power-up abilities" is `SpendUse::ActivateKeyword(AbilityKind::PowerUp)` (b149, a string until b151, [spend-special-uses]). Unread: Kang the Conqueror ("During that turn, power-up abilities can't be activated"), Wonder Man ("can be activated an additional time"), Advancing the Spirit ("the power-up cost of the first power-up ability you activate"); each breaks outside the kind.
