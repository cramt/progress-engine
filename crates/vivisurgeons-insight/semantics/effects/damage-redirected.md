# [damage-redirected]

**Text:** "All damage that would be dealt to you is dealt to enchanted creature instead." (Pariah; With Great Power . . ., Pariah's Shield's equipped creature, Empyrial Archangel's and Protector of the Crown's this creature), "All damage that would be dealt to enchanted creature is dealt to its controller instead." (Treacherous Link), "As long as this creature is untapped, all damage that would be dealt to you by unblocked creatures is dealt to this creature instead." (Veteran Bodyguard; Martyrs of Korlis's artifacts)

**Tree:** `Static::Replacement { event: DealsDamageTo { what: a source, or the sources said after "by", to }, instead: [Effect::RedirectDamage(new)] }`; rendered back in the card's own order, "all damage that would be dealt to <to> [by <what>] is dealt to <new> instead".

**Status:** settled (b110): a redirection effect, which replaces "damage dealt to one … player with the same damage dealt to another" (CR 614.9). The source and the amount stay the event's, so the effect holds only the new recipient; `ThatDamage` would need a source to name and none is said. The event is "a source would deal damage to", as [damage-would-be-dealt] reads "If damage would be dealt to". Static only: near miss in `all_damage_to_one_recipient_is_redirected_to_another`, "All damage that would be dealt to target creature this turn is dealt to you instead" (a one-turn effect with a target) is not read as this. Unread: "The next N damage that would be dealt to … is dealt to … instead" (en-Kor).

Amended b136: "to you and other permanents you control is dealt to …" (Ancient Adamantoise, Palisade Giant) reads, the recipient list joining with "and" before "is"; the one-turn effects with "this turn" are [redirect-this-turn]'s.
