# [possessive-activated-abilities]

**Text:** "Enchanted creature's activated abilities can't be activated." (Detainment Spell), "Its activated abilities can't be activated this turn." (Deadlock Trap), "Until your next turn, those permanents can't attack or block and their activated abilities can't be activated." (Mythos of Vadrok)

**Tree:** the static is `Restrict { what: <the owner>, rule: NoActivatedAbilities }`; the effect is `Effect::Restrict { what, rule: NoActivatedAbilities, dur }`, with `dur` the duration said, `Permanent` when none is (Xathrid Gorgon, as `restriction_lasting` reads it). "unless they're mana abilities" makes the rule `NoNonManaActivatedAbilities` ([non-mana-abilities-cant]).

Named rewrite `syn::possessive_activated_abilities`: "X's activated abilities" is "activated abilities of X" (Pithing Needle's wording), the abilities that object has, said with the owner first.

**Status:** settled (b148, adopted b150): the possessive and the "of" form name the same abilities, and CR 602.5 ("A player can't begin to activate an ability that's prohibited from being activated") is the rule both say; "its"/"their" is a reference bound like any other ([binders]). Near miss in `round_b150::possessive_activated_abilities_cant_be_activated`: "unless they're mana abilities" reads the other rule, never the bare one. Unread: Interdict ("Counter target activated ability from an artifact, creature, enchantment, or land. That permanent's activated abilities can't be activated this turn": it breaks at the end of its first sentence, and its "that permanent" would be the countered ability's source).
