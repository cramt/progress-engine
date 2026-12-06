# [each-and-each]

**Text:** "Multani gets +1/+1 for each land you control and each land card in your graveyard", "Artifact creatures and Heroes you control get +1/+1 for each Artificer you control and each Artificer card in your graveyard" (Cid)

**Tree:** two `Static::Modify` with the same bonus, one `per` each, as Eidolon of Countless Battles' "+1/+1 for each creature you control and +1/+1 for each Aura you control"

**Status:** settled: the bonus counts each object of either set; "and each" is Oracle's shorthand for the bonus said again, so the renderer says "+1/+1 for each … and +1/+1 for each …" and the round trip takes "and each …" through `syn::each_and_each`
