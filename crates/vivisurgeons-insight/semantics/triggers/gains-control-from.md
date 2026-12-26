# [gains-control-from]

**Text:** "Whenever an opponent gains control of a permanent from you" (Zidane, Tantalus Thief), "When you gain control of this enchantment from another player" (Risky Move, whose trigger reads; the line breaks later)

**Tree:** `Event::GainsControl { who, what, from }`, rendered back "<who> gain[s] control of <what> from <from>".

**Status:** settled (b145): control of a permanent passes from `from` to `who`, as a control-changing effect does. Not `LosesControl { who: You }` ([loses-control]): losing control also happens when the permanent leaves the battlefield (Khârn the Betrayer's ruling), and a permanent that leaves gives no one control of it, so Zidane makes no Treasure when your permanent dies. Read only as a trigger with "from" and a player after it. Unread: Risky Move's effect ("choose a creature you control and an opponent").
