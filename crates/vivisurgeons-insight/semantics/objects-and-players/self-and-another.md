# [self-and-another]

**Text:** "Whenever you attack with ~ and another legendary creature, draw a card." (Merry, Esquire of Rohan)

**Tree:** `AttacksWith { who: You, what: Objects { quant: SelfAndAtLeast { me: SelfRef, n: N(1) }, filter: <legendary creature> } }`

**Status:** settled (b90). The trigger is one declaration of attackers (CR 508.1) among which are this creature and at least one other object the filter names: `SelfAndAtLeast { n: N(1) }`, beside `SelfAnd` ("this creature and land creatures you control", every one) and `WithOthers` ("~ and other Knights", every other). "~ and another target creature" (Lady Sun) is two objects, the second a target, and stays a list. 1 corpus ability newly read.
