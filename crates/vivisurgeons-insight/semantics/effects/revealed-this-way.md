# [revealed-this-way]

**Text:** "cards revealed this way"

**Tree:** `Marked(Revealed)`, not "from among them"

**Status:** settled

---

**Text:** "As this land enters, you may reveal a Soldier card from your hand. This land enters tapped unless you revealed a Soldier card this way or you control a Soldier." (Fortified Beachhead, Temple of the Dragon Queen), "Create a 1/1 blue Fish creature token if you revealed it this way" (Fisher's Talent)

**Tree:** `Condition::ThisWay(Event::Reveals { who, what })`

**Status:** settled (b55): the reveal the card's own earlier words offered, as "you exiled … this way" and "you sacrificed … this way" read. Only with "this way": "If you revealed a Dragon card … as you cast this spell" (Draconic Roar) names the additional cost and is not this row
