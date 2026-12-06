# [cast-spending]

**Text:** "Spend only mana produced by creatures to cast this spell." (Myr Superion), "Spend only mana produced by basic lands to cast this spell." (Imperiosaur), "You can't spend mana to cast this spell." (Hogaak, Arisen Necropolis)

**Tree:** `Static::CastSpending(CastMana::ProducedBy(objects)

**Status:** CastMana::None)` | settled (b50): a rule on the mana that pays this spell's total cost (CR 601.2h), a closed choice: none at all, or only mana some objects produced. This spell only: "to cast creature spells" or "to cast it this way" after an alternative cost (Security Rhox) are not this and stay unread
