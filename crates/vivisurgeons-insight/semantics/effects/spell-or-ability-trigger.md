# [spell-or-ability-trigger]

**Text:** "Whenever you cast an instant or sorcery spell or activate an ability, if that spell's mana cost or that ability's activation cost contains {X}, copy that spell or ability" (Unbound Flourishing), "Whenever an opponent casts a spell or activates an ability, if mana from a Treasure was spent to cast it or activate it" (Vazi), "Whenever you cast an instant or sorcery spell that targets only ~ or activate an ability that targets only ~, copy that spell or ability" (Bill Potts)

**Tree:** the trigger's object is one spell or ability (`kind: SpellOrAbility`): each option binds its own object, and "that spell or ability" and "it" are `Bounds` of both, whichever was put on the stack ([or-either-object]); "double the value of X" is `Effect::DoubleX(Bound)`, and the condition `Condition::CostHasX`

**Status:** settled: an `Or` of a cast and an activation is one event that happened, of one object. Amended b44: the reference named the activation's binder alone, so a cast spell was never copied (Bill Potts, Unbound Flourishing)
