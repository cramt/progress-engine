# [ring-tempts]

**Text:** "Whenever the Ring tempts you, put a +1/+1 counter on each Wraith you control." (Nazgûl), "When the Ring tempts you, return this card from your graveyard to your hand." (Ringwraiths), Sauron, the Dark Lord, Sméagol, Helpful Guide

**Tree:** `Event::RingTempts(You)`, rendered "the Ring tempts you"; the effect "the Ring tempts you" is `Designation { who: You, what: RingTempts }` (since c4d8401a, b143)

**Status:** settled (b112): CR 701.54d, "Some abilities trigger 'Whenever the Ring tempts you.' The Ring tempts a player whenever they complete the actions in 701.54a, even if some or all of those actions were impossible", so it triggers on each temptation, a Ring-bearer chosen or not. Only "you" is read; no corpus line names another player (near miss in unit test `whenever_the_ring_tempts_you`). Unread: the intervening "if you chose a creature other than ~ as your Ring-bearer" (Aragorn, Faramir, Galadriel of Lothlórien, Gandalf, Friend of the Shire), "if you don't control a Ring-bearer" (Dúnedain Rangers), "the Ring has tempted you N or more times this game" (Frodo)
