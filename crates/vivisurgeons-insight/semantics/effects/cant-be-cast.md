# [cant-be-cast]

**Text:** "Noncreature spells with mana value 4 or greater can't be cast" (Gaddock Teeg), "Spells with the chosen name can't be cast" (Meddling Mage, Nevermore, Voidstone Gargoyle), "Creature spells can't be cast" (Aether Storm)

**Tree:** `Static::PlayerRestrict { who: Each, rules: [CantCast(spells)] }`, the same node as "Players can't cast …" (Archon of Valor's Reach); a named rewrite: Oracle's passive renders through `syn::cant_be_cast`

**Status:** settled (b34): a spell is cast by a player (CR 601.2), so a spell that "can't be cast" is one no player may cast, the restriction Archon of Valor's Reach says actively. The passive names no player, and every player is bound by it, so `who` is `Each`; it is not a property of the spell (nothing else about the spell changes). 5 corpus abilities
