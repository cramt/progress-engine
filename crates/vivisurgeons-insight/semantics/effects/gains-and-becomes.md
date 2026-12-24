# [gains-and-becomes]

**Text:** "He gains hexproof and becomes colorless until end of turn." (Miles Morales), "Target creature gains flying and becomes blue until end of turn." (Disciple of Kangee)

**Tree:** one `Becomes { types: [Color(..)], gains: [<keywords>], keeps: OtherTypes, dur }`, the tree "becomes black and gains fear until end of turn" already has

**Status:** settled (b123): one effect with one duration, whose color part and keyword part apply in their own layers (CR 613.1e, 613.1f) whatever order they are said in. Named rewrite `syn::gains_and_becomes` accepts the keywords said first. Read only before colors: "gains flying and becomes a Spirit" is refused, because a type after the keywords would need its keeps read too (near miss in `round_b123::gains_a_keyword_and_becomes_a_color`, failing when the colors-only check is dropped). Swept for "gains X and becomes <color>" in the unparsed lines: these two alone
