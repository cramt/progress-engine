# [until-no-one]

**Text:** "Repeat this process until no one puts a card onto the battlefield" (Hypergenesis, Eureka)

**Tree:** `If { cond: DoneThisWay { what: a card, how: PutOntoBattlefield }, then: [RepeatProcess] }` at the end of the `Process`, the shape of Tyrant of Discord's "If a nonland permanent is sacrificed this way, repeat this process"; rendered "if a card is put onto the battlefield this way, repeat this process", taking the printed sentence through one named rewrite (`syn::until_no_one`)

**Status:** settled (b57): Hypergenesis's ruling, "The process ends when all players (starting with you) choose not to put a card onto the battlefield during one loop of the process. It doesn't end the first time one player chooses not to", is a test after each pass of whether anything was put this way, not an event to wait for, so it is no `RepeatUntil`. Only "puts … onto the battlefield": Plague of Vermin's "until no one pays life" is not read yet
