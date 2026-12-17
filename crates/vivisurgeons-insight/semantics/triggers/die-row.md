# [die-row]

**Text:** "1—14 | You may choose new targets for that spell or ability.", "15+ | …", "20 | …"

**Tree:** `Ability::DieRow { from, to, effect }`, `to: None` for "N+", `Some(from)` for a single number

**Status:** settled: a results table's row means "If the result was in this range, [effect]" (CR 706.3a), and leans on the roll above it, so the lint reads it as continuing that line. "N+ |" in an instant or sorcery is a row, never a station threshold, which only a permanent has (Wyll's Reversal, Diviner's Portent, Gale's Redirection, Revivify read Station). A permanent's row is that permanent's ability, so the card rule of [referent-trigger] holds in it as in an activated ability: Iron Mastiff's "This creature deals damage equal to its power" is the card's power, and Journey to the Lost City's "Put all permanent cards exiled with this enchantment onto the battlefield, then sacrifice it" sacrifices the card, the singular "it" not being the cards said in the plural. A bare "it" in a row that names nothing is still Bound: refer does not cross lines, so Lightfoot Rogue's "It gets +1/+0" does not say it is the creature (open)

---

**Text:** "9 or less | …" (unparsed) between "… then roll a d20." and "20+ | Put those cards onto the battlefield tapped"

**Tree:** the 20+ row's "those cards" is `LinkedBound { line: 0, .. }`, the roll line's object, as in a row after a parsed row

**Status:** settled: every row continues the roll (CR 706.3a), and the only line that can stand between a roll and its rows is another row, so a row that doesn't parse leaves the roll's objects in place for the rows after it (`LineData::parsed` in backref.rs). A line that parses and is no row ends the roll. Druid of the Emerald Grove (10—19, 20+) and Mathise, Surge Channeler (20) read their roll line this way since b107
