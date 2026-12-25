# [keyword-cost-or]

**Text:** "Ward—Discard a card or pay {2}." (Titania, Rugged Rumbler), "Equip—Pay {3} or discard a card." (Bloodthorn Flail), "Equip—Pay {3} or remove a counter from this Equipment." (Gavel of the Righteous), "Reconfigure—Pay {2} or {E}{E}{E}." (Razorfield Ripper)

**Tree:** the keyword's `KeywordParam::Cost([Cost::OneOf([..])])`, one alternative per cost, as "As an additional cost to cast this spell, pay {4} or sacrifice …" (Annihilating Glare) reads: the payer pays one of them. Each alternative must be a single cost, or which costs "or" joins is ambiguous, and the line is refused. The renderer says a mana alternative inside `OneOf` as "pay {N}" (Oracle's word), another cost as itself.

**Status:** settled (b132). CR 702.21a: "Ward [cost]" means "counter that spell or ability unless that player pays [cost]", and a cost may be any of "paying mana, tapping permanents, sacrificing permanents, discarding cards, and so on" (CR 601.2f); an "or" in the cost is the player's choice of what to pay, as for an additional cost. Near miss in `keyword_cost_or_is_one_of_single_costs`: "Ward—Pay {2}, discard a card or pay 3 life." keeps no `OneOf` (red when the single-cost guard goes). Unread: an activated cost list with an "or" item ("{3}, {T}, Sacrifice an artifact or discard a nonland card:"), The Serpent Society's "Ward—Get five poison counters".
