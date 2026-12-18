# [dealt-damage-player]

**Text:** "Whenever you're dealt damage, put that many charge counters on this artifact." (Sun Droplet; Angelheart Vial, Blood Hound, Darien, King of Kjeldor, Lich, Living Artifact), "When you're dealt combat damage, sacrifice this creature." (Swarmborn Giant)

**Tree:** `Event::DealsDamageTo { what: a source, to: [Player(You)] }` and `DealsCombatDamageTo { what: a source, to: Player(You) }`; named rewrite `syn::dealt_damage_player`: "a source deals [combat] damage to you" -> "you're dealt [combat] damage"

**Status:** settled (b109): damage is always dealt by a source (CR 120.1), so being dealt damage is a source dealing it to you, the event "Whenever a source deals damage to you" (Azor's Elocutors) already prints; the trigger's "that many" is that damage's amount as there. Same reasoning as [damage-would-be-dealt] for replacements. Only "you": an object or another player "is dealt damage" stays `IsDealtDamage(Objects)` (Grievous Wound, War Elemental). Near miss in `you_are_dealt_damage_by_a_source`: "you're dealt noncombat damage" is not read as any damage. Unread: "the attacking player gains control of this artifact" after "Whenever you're dealt combat damage", and the past forms ("if you were dealt … this turn", "if you've been dealt damage by two or more creatures this turn").
