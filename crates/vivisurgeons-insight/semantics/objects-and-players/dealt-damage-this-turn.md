# [dealt-damage-this-turn]

**Text:** "Whenever a creature dealt damage by this creature this turn dies", "destroy target creature that was dealt damage this turn", "the number of opponents who were dealt combat damage this turn", "Destroy all creatures that dealt damage to you this turn"

**Tree:** `Post::WasDealtDamageThisTurn { by, combat }` for damage dealt to it, `Post::DealtDamageThisTurn(to)` for damage it dealt

**Status:** settled: a filter on what was damaged or what dealt it this turn; "that was", "who were" and the bare participle are the same filter (`syn::dealt_relative`). In a trigger, a source that is the card ("by this creature", "by ~") only says which creature, so the dying creature is the trigger's one object (Sengir Vampire's "that creature's toughness", Soul Collector's "return that card", [referent-trigger]); another source is an object of its own, which a reference may be: Vampiric Embrace's "put a +1/+1 counter on that creature" is the enchanted creature, the dead one being in a graveyard, so references there stay `Bound` (Scythe of the Wretched, Unscythe, Kumano's Blessing). 66 corpus abilities
