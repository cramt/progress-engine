# [face-down-pile]

**Text:** "Target opponent looks at the top four cards of your library and separates them into a face-down pile and a face-up pile. Put one pile into your hand and the other into your graveyard." (Fortune's Favor, Atris, Sauron's Ransom), "look at the top five cards of your library and separate them into a face-down pile and a face-up pile. An opponent chooses one of those piles." (Curator of Destinies, Riddles in the Dark)

**Tree:** `SeparatePiles { who, what, n: 2, faces: OneDown }`; every other split is `faces: Up`. "separates" continues the subject as the other third-person verbs do, so the player who looked separates

**Status:** settled (b78): the face-down pile's cards are seen only by the player who separated them until the pile moves (Fortune's Favor's ruling), which a choice of pile depends on, so it is a field and not wording. Either pile may be empty (CR 700.3d). "two face-down piles" (Phyrexian Portal) stays unread (near-miss test). Chancellor lowers only `faces: Up`
