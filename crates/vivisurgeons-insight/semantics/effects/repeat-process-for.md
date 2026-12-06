# [repeat-process-for]

**Text:** "Target opponent sacrifices a creature of their choice. If they can't, they lose 2 life and you draw a card. Then repeat this process for an enchantment and a planeswalker" (Invoke Despair)

**Tree:** the instructions before spelled out again for each object named, the first one object they name made that kind (`ast::process_for`), and the target player `That` in each again

**Status:** settled (b83): the shorthand undone (the 2026-10-13 ruling), as [same-way] spells out Balance; the instructions are followed in order (CR 608.2c), so the enchantment's sacrifice comes after the creature's "if they can't" is done, and the opponent is targeted once (CR 115.1), as [target-opponent-choice] reads Memoricide. Named rewrite: the renderer says a list that is its first instructions and then those again with another kind as "repeat this process for …" (`process_again`), or as written ("each opponent sacrifices a nontoken enchantment of their choice, then sacrifices a nontoken creature of their choice", Vile Mutilator, keeps its own words). Only a plain kind ("an enchantment"); Firemind's Foresight's "for instant cards with mana values 2 and 1" and Kathril's keywords are other shapes, not parsed. 1 tree
