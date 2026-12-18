# [owner-shuffles-it]

**Text:** "prevent that damage and that creature's owner shuffles it into their library" (Weeping Angel)

**Tree:** `ShuffleInto { who: OwnerOf(x), what: x }`: the "it" is the object the subject's owner was named by, the same reference; rendered with the object said again, taking "it" through one named rewrite (`syn::owner_shuffles_it`)

**Status:** settled (b113): "that creature's owner shuffles it" names one object twice, the creature and then its pronoun; the nearest-fit resolver bound "it" to the card itself (the event's subject), which would shuffle Weeping Angel away. Read only when both are references back
