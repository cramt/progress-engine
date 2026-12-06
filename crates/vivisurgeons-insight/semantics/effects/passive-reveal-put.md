# [passive-reveal-put]

**Text:** "If a card would be put into enchanted player's graveyard from anywhere, instead that card is revealed and put on the bottom of that player's library" (Wheel of Sun and Moon)

**Tree:** `[Reveal { who: You, what }, Move { what, to }]`, the tree of "reveal that card and put it on the bottom of that player's library"

**Status:** settled (b74): an instruction with no subject is done by the ability's controller, who follows its instructions (CR 608.2c), as "reveal ~ and shuffle it into its owner's library instead" (Blightsteel Colossus) is `Reveal { who: You }`. Named rewrite `syn::passive_reveal_put`. Read only with a reference as the subject (near-miss test with "a card")
