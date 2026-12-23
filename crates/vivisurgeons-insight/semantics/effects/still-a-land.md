# [still-a-land]

**Text:** "… until end of turn. It's still a land."

**Tree:** `Keeps::Listed`, as "that's still a land"

**Status:** settled: CR 205.1b names both forms

---

**Text:** "Target land you control becomes an X/X Elemental creature with trample and haste until end of turn, where X is the number of enchantments you control. It's still a land." (Destiny Spinner, Vastwood Animist, Cactus Preserve, Jolrael, Obuun)

**Tree:** `Where { then: [Becomes { keeps: Listed([Type("land")]), .. }], x }`: the same `Keeps::Listed` inside the `Where`

**Status:** settled (b96): the sentence after X's definition says what the becomes keeps, as it does right after the duration; X defines the size and the kept types are a separate fact of the same effect. Read only when the becomes said nothing of what it keeps (its keeps are the ones its types imply): "in addition to its other types, …, where X is …. It's still a land." is refused. The renderer says the sentence after ", where X is …" as one more form of `syn::where_x_after`.

---

**Text:** "All lands you control become 1/1 creatures until end of turn. They're still lands." (Life // Death, Natural Affinity, Sylvan Awakening, Jolrael, Empress of Beasts, Thelonite Druid, Kamahl's Will)

**Tree:** the same `Keeps::Listed`, the plural noun read as its type (`Listed([Type("land")])`)

**Status:** settled (b117): the plural of "It's still a land." for a subject of several objects, CR 205.1b as above. Only a subject said in the sentence itself: after a subject that refers back ("They become 6/6 Elemental creatures. They're still lands.", Nissa, Vastwood Seer; Nissa, Steward of Elements; Nissa, Worldwaker's "Those lands become …") the renderer says the reference "it", which carries no number, so those three stay unread until a reference keeps its number. A singular noun after "They're still" is refused (unit test)
