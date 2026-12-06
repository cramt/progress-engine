# [in-pile]

**Text:** "That player sacrifices all permanents in the pile of their choice" (Liliana of the Veil), "Destroy all creatures in the pile of that player's choice" (Do or Die)

**Tree:** `Post::InPile(pile)`: the objects of that pile, the pile a reference to what was separated (`kind: Pile`, `ChosenBy`), as Death or Glory's "the pile of an opponent's choice"

**Status:** settled (b76): a pile is no zone (CR 700.3c: "Objects grouped into piles don’t leave the zone they’re currently in"), so this is not `Post::In`, and the filter keeps its own noun ("all permanents", "all creatures") where the pile alone would drop it. Read only when what follows "in" is a pile (near-miss test). 2 abilities: Liliana of the Veil (mtgo-logs), Do or Die
