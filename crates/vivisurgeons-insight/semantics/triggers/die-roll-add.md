# [die-roll-add]

**Text:** "Roll a d20 and add the number of cards in your hand" (Diviner's Portent), "Exile target spell, then roll a d20 and add that spell's mana value" (Gale's Redirection), "add the toughness of the creature you sacrificed this way" (Danse Macabre), "add the total mana value of those cards" (Song of Inspiration)

**Tree:** `Effect::RollDie { sides, add: Some(amount) }`: the modifier is a field of the roll, read as a measure (what "equal to" takes), so the results table ([die-row]) reads the natural result plus it; `add: None` is a plain roll. "and add" followed by mana ("Roll a d20 and add {G}") is a separate `AddMana`, never a modifier

**Status:** settled (b63): CR 706.2, "The instruction may include modifiers to the roll which add to or subtract from the natural result … After considering all applicable modifiers, the final number is the result of the die roll", and CR 706.3b puts the roll, the modifiers printed in its paragraph and the table in one ability. `RollDie(u32)` became the struct, a representation change proved by rewriting back (44 trees, identical). With line 0 read, the rows' "the exiled card" and "those cards" bind to that line's target as a `LinkedBound` ([binders], a die's roll line): Gale's Redirection's two rows and Song of Inspiration's 1—14 row were `Unresolved`. Danse Macabre's "the toughness of the creature you sacrificed this way" is `Bound` to what each player sacrificed, and its `MarkedBy { how: Sacrificed, by: You }` picks yours from them

---

**Text:** "Roll a d20 and add the number of creature cards in your graveyard that were put there from the battlefield this turn. … 15+ | Return those cards from your graveyard to the battlefield." (Revivify)

**Tree:** line 0 is `With { bind: [the counted cards, quant Plural], then: [RollDie { add: Some(CountOf(Introduced(0))) }] }` and the row's "those cards" is `LinkedBound { line: 0, binder: 0 }`

**Status:** settled (b107): the objects a roll's modifier counts are said as the roll resolves, and a row's "those cards" can mean no others (CR 706.3a, each row continues the roll). Only a `CountOf` directly under `RollDie`'s `add` introduces its objects; a count in any other amount stays a measure that nothing refers back to (`Collect::place` in backref.rs). The binder is dropped where no row refers back, so Diviner's Portent's "the number of cards in your hand" keeps its plain `CountOf`
