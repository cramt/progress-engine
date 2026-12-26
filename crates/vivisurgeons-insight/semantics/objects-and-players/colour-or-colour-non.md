# [colour-or-colour-non]

**Text:** "Destroy target blue or black noncreature permanent." (Display of Dominance)

**Tree:** each colour with the excluded type: `alts: [[Color(Blue), Non("creature")], [Color(Black), Non("creature")]]`, `kind: Some(Permanent)`. Rendered back as the colours, then the "non-" words once ("blue or black noncreature permanent").

**Status:** settled (b139): "noncreature" modifies "permanent", the noun both colours describe, as "creature" does in "white or black creature" (`[[White, creature], [Black, creature]]`); read with the last colour alone, a blue creature would be a legal target. The guard: the last alternative opens on a colour and its colours are followed by `Non(_)` words; those words go to each earlier alternative that is colours alone. "tapped or black noncreature permanent" keeps `[[State(Tapped)], [Color(Black), Non("creature")]]` (near miss in `round_b139::a_colour_or_colour_non_type_excludes_the_type_from_both`, which fails when any untyped alternative takes the words). The only "colour or colour non-type" phrase in the corpus at b139 (grep of every face's text); moved 1 tree.
