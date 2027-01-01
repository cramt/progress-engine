//! Combat (CR 506.1): who may attack and block, the restrictions and
//! requirements on it, and combat damage.

use super::*;

impl Game {
    /// CR 508.1a, 302.6, 702.3b: untapped creatures `p` controls that have
    /// been theirs since their turn began, or have haste, and lack
    /// defender, and no static says they can't attack (CR 508.1c).
    pub(super) fn can_attack(&self, p: PlayerId) -> Vec<ObjectId> {
        let began = self.player(p).turn_began;
        let all = self.characteristics();
        all.iter()
            .filter(|(id, c)| {
                let perm = &self.permanents[*id];
                c.controller == p
                    && c.is(CardType::Creature)
                    && !perm.tapped
                    && (began.is_some_and(|t| perm.since < t)
                        || c.has(Keyword::Haste)
                        || self.hasty.contains(&perm.card))
                    && !c.has(Keyword::Defender)
                    && !self.restrained(**id, &all, true)
            })
            .map(|(id, _)| *id)
            .collect()
    }

    /// Whether `ops` set the card types of an object of `set` that has a
    /// subtype of no set the engine knows (an Aura, an Equipment), which
    /// may or may not go with the card types it loses (CR 205.1a): refused
    /// by name.
    pub(super) fn sets_unknown_subtypes(
        &self,
        at: &Resuming,
        set: &[ObjectId],
        ops: &[model::Op],
    ) -> bool {
        if !ops.iter().any(|o| matches!(o, model::Op::SetTypes { .. })) {
            return false;
        }
        let all = self.characteristics();
        let unknown = set.iter().any(|o| {
            all.get(o)
                .is_some_and(|c| c.subtypes.iter().any(|s| matches!(s, Subtype::Other(_))))
        });
        if unknown {
            self.unknowable
                .borrow_mut()
                .get_or_insert_with(|| Rejected::Refused {
                    card: self
                        .face_name(at.what.card())
                        .unwrap_or("an instruction")
                        .to_string(),
                    refusal: Unrunnable::new(
                        "card types set on an object with a subtype of no set",
                        "sets the card types of an object whose subtypes it can't tell \
                         are of the types it loses",
                    ),
                });
        }
        unknown
    }

    /// Whether a static the permanent still has keeps it from untapping
    /// in its controller's untap step (CR 502.3).
    pub(super) fn stays_tapped(&self, id: ObjectId, chars: &Chars) -> bool {
        let Some(runs) = self
            .known(self.permanents[&id].card)
            .and_then(|k| k.runs.as_ref().ok())
        else {
            // zero: a card the engine can't run is refused before it
            // reaches the battlefield, and a hidden one (face down) has no
            // abilities to keep it tapped (CR 708.2a).
            return false;
        };
        chars
            .abilities
            .iter()
            .any(|a| matches!(a, Ability::Unread(n) if runs.doesnt_untap.contains(n)))
    }

    /// Whether a static keeps the permanent from attacking (or, `attack`
    /// false, blocking) now: one a permanent still has whose filter
    /// matches it as that permanent sees it (its own, or Pacifism's
    /// enchanted creature), while its "as long as" holds and its "unless"
    /// doesn't (CR 508.1c, 509.1b, 611.3a).
    pub(super) fn restrained(
        &self,
        id: ObjectId,
        all: &BTreeMap<ObjectId, Chars>,
        attack: bool,
    ) -> bool {
        all.iter().any(|(src, chars)| {
            let Some(runs) = self
                .known(self.permanents[src].card)
                .and_then(|k| k.runs.as_ref().ok())
            else {
                // zero: a card the engine can't run is refused before it
                // reaches the battlefield, and a face-down one has no
                // abilities (CR 708.2a).
                return false;
            };
            chars.abilities.iter().any(|a| {
                let Ability::Unread(n) = a else { return false };
                let Some(rule) = runs.combat_rules.get(n) else {
                    return false;
                };
                if !(if attack { rule.attack } else { rule.block }) {
                    return false;
                }
                let object = &self.battlefield.objects[src];
                let on = rule.on.matches(&Seen {
                    id,
                    chars: &all[&id],
                    source: *src,
                    source_chars: chars,
                    source_attached_to: object.attached_to,
                    source_chosen: object.chosen_type.as_ref(),
                    token: self.battlefield.objects[&id].token,
                    counters: &self.battlefield.objects[&id].counters,
                    tapped: self.permanents.get(&id).map(|p| p.tapped),
                    attacking: self.battlefield.attacking.contains(&id),
                    blocking: self.battlefield.blocking.contains(&id),
                    source_defending: self.defending(*src),
                });
                let exists = match &rule.while_ {
                    None => true,
                    Some(lower::While::CardsInYourGraveyard(count)) => count
                        .holds(self.players[chars.controller.0 as usize].graveyard.len() as u32),
                };
                let excused = match &rule.unless {
                    None => false,
                    Some(lower::Unless::YouControl(cond)) => {
                        self.you_control(cond, *src, chars, all)
                    }
                    Some(lower::Unless::YouCastThisTurn(f)) => self
                        .cast_this_turn
                        .iter()
                        .any(|(q, c)| *q == chars.controller && f.matches(c)),
                };
                on && exists && !excused
            })
        })
    }

    /// CR 508.1d: the creatures of `can` a requirement of their own makes
    /// attack. Each restriction the engine knows binds one attacker and
    /// one defender at a time, so the most requirements obeyable is each
    /// such creature attacking some player it may attack at no cost; one
    /// only a cost lets attack isn't required to (its controller "is not
    /// required to pay that cost"). Battles and planeswalkers aren't
    /// offered as defenders (`defenders` is players, CR 506.3), so one free
    /// to attack only a battle is wrongly let stay home; a replayed line
    /// attacking either is unfollowed by name.
    pub(super) fn must_attack_now(
        &self,
        can: &[ObjectId],
        defenders: &[PlayerId],
    ) -> Vec<ObjectId> {
        let all = self.characteristics();
        can.iter()
            .filter(|c| self.must_attack(**c, &all))
            .filter(|c| {
                defenders
                    .iter()
                    .any(|d| self.attack_cost(&[(**c, *d)]) == Some(ManaCost::default()))
            })
            .copied()
            .collect()
    }

    /// Whether the permanent has an "attacks each combat if able" of its
    /// own it still has (CR 508.1d).
    pub(super) fn must_attack(&self, id: ObjectId, all: &BTreeMap<ObjectId, Chars>) -> bool {
        let Some(runs) = self
            .known(self.permanents[&id].card)
            .and_then(|k| k.runs.as_ref().ok())
        else {
            return false;
        };
        all[&id]
            .abilities
            .iter()
            .any(|a| matches!(a, Ability::Unread(n) if runs.must_attack.contains(n)))
    }

    /// CR 508.1c, 508.1h: the total mana the attack `declared` costs, or
    /// `None` if it disobeys a restriction: each attacker a permanent's
    /// rule matches attacking that permanent's controller can't, or costs
    /// that rule's tax.
    pub(super) fn attack_cost(&self, declared: &[(ObjectId, PlayerId)]) -> Option<ManaCost> {
        let all = self.characteristics();
        let mut total = ManaCost::default();
        for (id, chars) in &all {
            let Some(runs) = self
                .known(self.permanents[id].card)
                .and_then(|k| k.runs.as_ref().ok())
            else {
                continue;
            };
            for a in &chars.abilities {
                let Ability::Unread(n) = a else { continue };
                let Some(rule) = runs.attack_rules.get(n) else {
                    continue;
                };
                let source = &self.battlefield.objects[id];
                let n = declared
                    .iter()
                    .filter(|(a, d)| {
                        *d == chars.controller
                            && rule.attackers.matches(&Seen {
                                id: *a,
                                chars: &all[a],
                                source: *id,
                                source_chars: chars,
                                source_attached_to: source.attached_to,
                                source_chosen: source.chosen_type.as_ref(),
                                token: self.battlefield.objects[a].token,
                                counters: &self.battlefield.objects[a].counters,
                                tapped: self.permanents.get(a).map(|p| p.tapped),
                                attacking: false,
                                blocking: false,
                                source_defending: self.defending(*id),
                            })
                    })
                    .count() as u32;
                match &rule.tax {
                    None if n > 0 => return None,
                    None => {}
                    Some(each) => total = total.plus(&each.times(n)),
                }
            }
        }
        Some(total)
    }

    /// CR 509.1a: untapped creatures `p` controls that no static, and no
    /// "can't block this turn", says can't block (CR 509.1b).
    pub(super) fn can_block(&self, p: PlayerId) -> Vec<ObjectId> {
        let all = self.characteristics();
        all.iter()
            .filter(|(id, c)| {
                c.controller == p
                    && c.is(CardType::Creature)
                    && !self.permanents[*id].tapped
                    && !self.restrained(**id, &all, false)
                    && !self.cant_block.contains(id)
            })
            .map(|(id, _)| *id)
            .collect()
    }

    /// The player `o` is attacking, or was until it was removed from
    /// combat or left (CR 508.5): "defending player" for its abilities.
    pub(super) fn defending(&self, o: ObjectId) -> Option<PlayerId> {
        self.combat.as_ref()?.defended.get(&o).copied()
    }

    /// CR 509.1a–c: each blocker one of `p`'s untapped creatures, blocking
    /// one creature attacking `p`, no restriction disobeyed, and as many
    /// requirements obeyed as any such declaration could (CR 509.1c:
    /// provoke's, CR 702.39a).
    pub(super) fn legal_blocks(
        &self,
        p: PlayerId,
        declared: &[(ObjectId, ObjectId)],
    ) -> Result<bool, Rejected> {
        let Decision::Blockers { can, attackers, .. } = self.decision() else {
            return Ok(false);
        };
        let chars = self.characteristics();
        let mut seen = BTreeSet::new();
        let shape = declared.iter().all(|(b, a)| {
            can.contains(b) && attackers.contains(a) && seen.insert(*b) && chars[b].controller == p
        });
        if !shape || !self.unrestricted(&chars, p, &attackers, declared) {
            return Ok(false);
        }
        // Each requirement counts, so one made twice (two instances of
        // provoke, CR 702.39b) is obeyed twice by one block.
        let mut required: BTreeMap<(ObjectId, ObjectId), usize> = BTreeMap::new();
        for r in self.combat.iter().flat_map(|c| &c.must_block) {
            let (b, a) = r;
            if can.contains(b) && chars[b].controller == p && attackers.contains(a) {
                *required.entry(*r).or_insert(0) += 1;
            }
        }
        let required: Vec<((ObjectId, ObjectId), usize)> = required.into_iter().collect();
        if required.len() > 16 {
            return Err(Rejected::Refused {
                card: "a requirement to block".into(),
                refusal: Unrunnable::new(
                    "more than 16 requirements to block",
                    "the game can't weigh more than 16 requirements to block (CR 509.1c) yet",
                ),
            });
        }
        let obeyed = |d: &[(ObjectId, ObjectId)]| -> usize {
            required
                .iter()
                .filter(|(r, _)| d.contains(r))
                .map(|(_, n)| n)
                .sum()
        };
        let here = obeyed(declared);
        // Every set of requirements one declaration could obey, each blocker
        // in one: if one obeying more than this one can be completed to a
        // declaration with no restriction disobeyed, this one is illegal.
        Ok((0u32..1 << required.len()).all(|bits| {
            let set: Vec<(ObjectId, ObjectId)> = (0..required.len())
                .filter(|k| bits & (1 << k) != 0)
                .map(|k| required[k].0)
                .collect();
            let mut blockers = BTreeSet::new();
            obeyed(&set) <= here
                || !set.iter().all(|(b, _)| blockers.insert(*b))
                || !self.completes(&chars, p, &can, &attackers, set)
        }))
    }

    /// Whether blocks with these, and perhaps more of `can` (a creature
    /// blocked by fewer than `fewest_blockers` needs more), disobey no
    /// restriction.
    pub(super) fn completes(
        &self,
        chars: &BTreeMap<ObjectId, Chars>,
        p: PlayerId,
        can: &[ObjectId],
        attackers: &[ObjectId],
        declared: Vec<(ObjectId, ObjectId)>,
    ) -> bool {
        if self.unrestricted(chars, p, attackers, &declared) {
            return true;
        }
        let Some(lone) = attackers.iter().find(|a| {
            let by = declared.iter().filter(|(_, x)| x == *a).count();
            by > 0 && by < self.fewest_blockers(chars, **a)
        }) else {
            return false;
        };
        can.iter()
            .filter(|c| chars[*c].controller == p && !declared.iter().any(|(b, _)| b == *c))
            .any(|c| {
                let mut more = declared.clone();
                more.push((*c, *lone));
                self.completes(chars, p, can, attackers, more)
            })
    }

    /// No restriction on blocking disobeyed: a creature with flying
    /// blocked only by creatures with flying or reach (CR 702.9b), one
    /// with menace by two or more (CR 702.111b), and one with protection
    /// by none with its quality (CR 702.16f).
    pub(super) fn unrestricted(
        &self,
        chars: &BTreeMap<ObjectId, Chars>,
        p: PlayerId,
        attackers: &[ObjectId],
        declared: &[(ObjectId, ObjectId)],
    ) -> bool {
        attackers.iter().all(|a| {
            let by: Vec<ObjectId> = declared
                .iter()
                .filter(|(_, x)| x == a)
                .map(|(b, _)| *b)
                .collect();
            let flying = chars[a].has(Keyword::Flying);
            let menace = chars[a].has(Keyword::Menace);
            // CR 702.14c: the defending player controls a land of a
            // type it walks.
            let walked = chars.values().any(|c| {
                c.controller == p
                    && c.is(CardType::Land)
                    && c.subtypes.iter().any(|s| {
                        matches!(s, Subtype::BasicLand(t)
                            if chars[a].has(Keyword::Landwalk(*t)))
                    })
            });
            (!walked || by.is_empty())
                && self.evades_none(chars, *a, &by)
                && by.iter().all(|b| self.may_block(chars, *b, *a))
                && (!menace || by.is_empty() || by.len() >= 2)
                // CR 702.16f.
                && by.iter().all(|b| !chars[a].protected_from(&chars[b]))
                // CR 702.28b.
                && by
                    .iter()
                    .all(|b| chars[a].has(Keyword::Shadow) == chars[b].has(Keyword::Shadow))
                && (!flying
                    || by
                        .iter()
                        .all(|b| chars[b].has(Keyword::Flying) || chars[b].has(Keyword::Reach)))
        })
    }

    /// CR 509.1b: blocker `b` blocking attacker `a` disobeys none of the
    /// statics of its own it still has that say what it may block
    /// (Dreamcaller Siren's "can block only creatures with flying").
    pub(super) fn may_block(
        &self,
        chars: &BTreeMap<ObjectId, Chars>,
        b: ObjectId,
        a: ObjectId,
    ) -> bool {
        let Some(runs) = self
            .known(self.permanents[&b].card)
            .and_then(|k| k.runs.as_ref().ok())
        else {
            // zero: a face-down blocker has no abilities (CR 708.2), and
            // only a card that runs enters (`runs_of`).
            return true;
        };
        let source = &self.battlefield.objects[&b];
        chars[&b].abilities.iter().all(|ab| {
            let Ability::Unread(n) = ab else { return true };
            runs.blocks_only.get(n).is_none_or(|f| {
                f.matches(&Seen {
                    id: a,
                    chars: &chars[&a],
                    source: b,
                    source_chars: &chars[&b],
                    source_attached_to: source.attached_to,
                    source_chosen: source.chosen_type.as_ref(),
                    token: self.battlefield.objects[&a].token,
                    counters: &self.battlefield.objects[&a].counters,
                    tapped: self.permanents.get(&a).map(|p| p.tapped),
                    attacking: true,
                    blocking: false,
                    source_defending: self.defending(b),
                })
            })
        })
    }

    /// CR 509.1b: attacker `a` blocked by `by` disobeys none of the
    /// statics of its own it still has that restrict its blockers.
    pub(super) fn evades_none(
        &self,
        chars: &BTreeMap<ObjectId, Chars>,
        a: ObjectId,
        by: &[ObjectId],
    ) -> bool {
        if self.cant_be_blocked.contains(&a) && !by.is_empty() {
            return false;
        }
        let Some(runs) = self
            .known(self.permanents[&a].card)
            .and_then(|k| k.runs.as_ref().ok())
        else {
            return true;
        };
        let source = &self.battlefield.objects[&a];
        let matches = |f: &Filter, b: ObjectId| {
            f.matches(&Seen {
                id: b,
                chars: &chars[&b],
                source: a,
                source_chars: &chars[&a],
                source_attached_to: source.attached_to,
                source_chosen: source.chosen_type.as_ref(),
                token: self.battlefield.objects[&b].token,
                counters: &self.battlefield.objects[&b].counters,
                tapped: self.permanents.get(&b).map(|p| p.tapped),
                attacking: false,
                blocking: false,
                source_defending: self.defending(a),
            })
        };
        chars[&a].abilities.iter().all(|ab| {
            let Ability::Unread(n) = ab else { return true };
            match runs.evasions.get(n) {
                None => true,
                Some(lower::Evasion::Unblockable) => by.is_empty(),
                Some(lower::Evasion::By(f)) => by.iter().all(|b| !matches(f, *b)),
                Some(lower::Evasion::ExceptBy(f)) => by.iter().all(|b| matches(f, *b)),
                Some(lower::Evasion::AtMostOne) => by.len() <= 1,
                Some(lower::Evasion::AtLeast(k)) => by.is_empty() || by.len() >= *k as usize,
            }
        })
    }

    /// The fewest creatures that may block attacker `a`, if any do: two
    /// with menace (CR 702.111b), and as many as a static of its own says
    /// ("can't be blocked except by three or more creatures") (CR
    /// 509.1b), so a declaration obeying a requirement with fewer may be
    /// completed with more (CR 509.1c).
    fn fewest_blockers(&self, chars: &BTreeMap<ObjectId, Chars>, a: ObjectId) -> usize {
        let menace = if chars[&a].has(Keyword::Menace) { 2 } else { 1 };
        let Some(runs) = self
            .known(self.permanents[&a].card)
            .and_then(|k| k.runs.as_ref().ok())
        else {
            return menace;
        };
        chars[&a]
            .abilities
            .iter()
            .filter_map(|ab| match ab {
                Ability::Unread(n) => match runs.evasions.get(n) {
                    Some(lower::Evasion::AtLeast(k)) => Some(*k as usize),
                    _ => None,
                },
                _ => None,
            })
            .fold(menace, usize::max)
    }

    /// CR 508.1h: the attack's total cost, owed before `declared` attack,
    /// `exerted` among them.
    pub(super) fn pay_attack(
        &mut self,
        player: PlayerId,
        declared: Vec<(ObjectId, PlayerId)>,
        exerted: Vec<ObjectId>,
        owed: ManaCost,
    ) {
        if owed == ManaCost::default() {
            self.declare_attackers(player, &declared, &exerted);
        } else {
            self.waiting = Waiting::PayAttack {
                player,
                declared,
                exerted,
                owed,
            };
        }
    }

    /// Of `declared`, the attackers that may be exerted as they attack:
    /// those with an exert ability they still have (CR 701.43d).
    pub(super) fn exertable(&self, declared: &[(ObjectId, PlayerId)]) -> Vec<ObjectId> {
        let chars = self.characteristics();
        declared
            .iter()
            .map(|(a, _)| *a)
            .filter(|a| {
                self.known(self.permanents[a].card)
                    .and_then(|k| k.runs.as_ref().ok())
                    .is_some_and(|runs| {
                        runs.exerts
                            .iter()
                            .any(|n| chars[a].abilities.contains(&Ability::Unread(*n)))
                    })
            })
            .collect()
    }

    /// CR 508.1b–f, 508.1m: the attackers attack, tapping unless they
    /// have vigilance (CR 702.20b), and what waits for them triggers, an
    /// exerted one's "when you do" too (CR 701.43d, 607.2h); then the
    /// active player gets priority (CR 508.2).
    pub(super) fn declare_attackers(
        &mut self,
        p: PlayerId,
        declared: &[(ObjectId, PlayerId)],
        exerted: &[ObjectId],
    ) {
        let chars = self.characteristics();
        let mut combat = Combat::default();
        for (a, d) in declared {
            combat.attackers.insert(*a, *d);
            combat.defended.insert(*a, *d);
            self.attacked_this_turn.insert(*a);
            if !chars[a].has(Keyword::Vigilance) {
                self.tap(*a);
            }
        }
        self.battlefield.attacking = combat.attackers.keys().copied().collect();
        self.combat = Some(combat);
        if !declared.is_empty() {
            self.trigger_on(Event::Attacked(declared.iter().map(|(a, _)| *a).collect()));
        }
        // CR 701.43a: each won't untap during `p`'s next untap step.
        for e in exerted {
            self.exerted.push_back((*e, p));
        }
        if !exerted.is_empty() {
            self.trigger_on(Event::Exerted(exerted.to_vec()));
        }
        self.give_priority(p, 0);
    }

    /// CR 506.4: a permanent removed from combat stops being an
    /// attacking, blocking, blocked or unblocked creature; a creature it
    /// blocked stays blocked (CR 509.1h).
    pub(super) fn remove_from_combat(&mut self, o: ObjectId) {
        if let Some(combat) = self.combat.as_mut() {
            combat.attackers.remove(&o);
            combat.blockers.remove(&o);
            combat.blocked.remove(&o);
        }
        self.battlefield.attacking.remove(&o);
        self.battlefield.blocking.remove(&o);
    }

    /// CR 509.1: each defending player in turn order from the active
    /// player declares blockers, then the active player gets priority (CR
    /// 509.2).
    pub(super) fn declare_blockers(&mut self, mut rest: Vec<PlayerId>) {
        while !rest.is_empty() {
            let p = rest.remove(0);
            if !self.can_block(p).is_empty() {
                self.waiting = Waiting::Blockers { player: p, rest };
                return;
            }
        }
        // zero: no combat was begun, so no creature attacks.
        let unblocked: Vec<ObjectId> = self
            .combat
            .as_ref()
            .map(|c| {
                c.attackers
                    .keys()
                    .filter(|a| !c.blocked.contains(*a))
                    .copied()
                    .collect()
            })
            .unwrap_or_default();
        if !unblocked.is_empty() {
            self.trigger_on(Event::Unblocked(unblocked));
        }
        self.give_priority(self.active, 0);
    }

    /// A creature's power as it assigns damage, 0 if it has none.
    pub(super) fn power(&self, id: ObjectId) -> u32 {
        self.characteristics()
            .get(&id)
            .and_then(|c| c.pt)
            .map_or(0, |p| p.power.max(0) as u32)
    }

    /// The damage that is lethal to `to` from `source` (CR 702.19b): the
    /// creature's toughness less the damage on it, 1 from a source with
    /// deathtouch (CR 702.2c), 0 for a player.
    pub(super) fn lethal(&self, source: ObjectId, to: Target) -> u32 {
        let Target::Object(o) = to else { return 0 };
        let chars = self.characteristics();
        if chars
            .get(&source)
            .is_some_and(|c| c.has(Keyword::Deathtouch))
        {
            return 1;
        }
        let toughness = chars.get(&o).and_then(|c| c.pt).map_or(0, |p| p.toughness);
        let marked = self.permanents.get(&o).map_or(0, |p| p.damage as i32);
        (toughness - marked).max(0) as u32
    }

    /// CR 510.1, 510.4: the creatures that assign combat damage in this
    /// step, attackers first, then each assigns it.
    pub(super) fn combat_damage(&mut self, first: bool) {
        let Some(combat) = self.combat.clone() else {
            return self.give_priority(self.active, 0);
        };
        let chars = self.characteristics();
        let strikes = |id: &ObjectId| {
            let c = &chars[id];
            let fs = c.has(Keyword::FirstStrike);
            let ds = c.has(Keyword::DoubleStrike);
            if first {
                fs || ds
            } else {
                !combat.struck.contains(id) || ds
            }
        };
        let left: Vec<ObjectId> = combat
            .attackers
            .keys()
            .chain(combat.blockers.keys())
            .filter(|id| chars.contains_key(id) && strikes(id) && self.power(**id) > 0)
            .copied()
            .collect();
        self.assign_from(left, Vec::new(), first);
    }

    /// Each creature in `left` assigns its combat damage (CR 510.1a–d): an
    /// unblocked attacker to the player it attacks, a blocked one to its
    /// blocker, its controller dividing it among two or more or, with
    /// trample, past them to the player (CR 702.19b); a blocker to the
    /// attacker it blocks. Then it is dealt at once (CR 510.2).
    pub(super) fn assign_from(
        &mut self,
        mut left: Vec<ObjectId>,
        mut assigned: Assigned,
        first: bool,
    ) {
        let combat = self.combat.clone().unwrap_or_default();
        while !left.is_empty() {
            let id = left.remove(0);
            let power = self.power(id);
            if let Some(defender) = combat.attackers.get(&id) {
                let blockers: Vec<ObjectId> = combat
                    .blockers
                    .iter()
                    .filter(|(b, a)| **a == id && self.permanents.contains_key(*b))
                    .map(|(b, _)| *b)
                    .collect();
                let chars = self.characteristics();
                // CR 800.4e: combat damage that would be assigned to a
                // player who has left the game isn't, so an unblocked
                // attacker of theirs assigns none and a trampler only to
                // its blockers.
                let player = (!self.player(*defender).left).then_some(Target::Player(*defender));
                let trample = chars[&id].has(Keyword::Trample) && player.is_some();
                match (blockers.as_slice(), player) {
                    // CR 510.1b.
                    (_, Some(player)) if !combat.blocked.contains(&id) => {
                        assigned.push((id, player, power))
                    }
                    (_, None) if !combat.blocked.contains(&id) => {}
                    // CR 510.1c, 702.19e.
                    ([], Some(player)) if trample => assigned.push((id, player, power)),
                    ([], _) => {}
                    ([b], _) if !trample => assigned.push((id, Target::Object(*b), power)),
                    _ => {
                        let mut to: Vec<Target> =
                            blockers.iter().map(|b| Target::Object(*b)).collect();
                        to.extend(player.filter(|_| trample));
                        self.waiting = Waiting::Assign {
                            player: chars[&id].controller,
                            source: id,
                            to,
                            left,
                            assigned,
                            first,
                        };
                        return;
                    }
                }
            } else if let Some(a) = combat.blockers.get(&id) {
                // CR 510.1d.
                if self.permanents.contains_key(a) && combat.attackers.contains_key(a) {
                    assigned.push((id, Target::Object(*a), power));
                }
            }
        }
        // CR 510.2: dealt simultaneously, each source's at once.
        let chars = self.characteristics();
        let sources: BTreeSet<ObjectId> = assigned.iter().map(|(s, _, _)| *s).collect();
        let mut dealt: BTreeMap<ObjectId, u32> = BTreeMap::new();
        let mut hit_players: Vec<(ObjectId, PlayerId, PlayerId, u32)> = Vec::new();
        let mut dealt_by: Vec<(ObjectId, u32)> = Vec::new();
        let mut damaged_by: Vec<(ObjectId, ObjectId, u32)> = Vec::new();
        self.lost_together = Some(BTreeMap::new());
        for s in &sources {
            // CR 615.6: damage a shield, or Fog's prevention of all
            // combat damage, prevents is never dealt; CR 615.12: none,
            // while damage can't be prevented.
            let shielded = |t: &Target| {
                !self.unpreventable
                    && (self.combat_damage_prevented
                        || self.shields.iter().any(|sh| {
                            (sh.by && sh.of == *s) || (sh.to && *t == Target::Object(sh.of))
                        }))
            };
            let (hits, stopped): (Vec<_>, Vec<_>) = assigned
                .iter()
                .filter(|(x, _, _)| x == s)
                .map(|(_, t, n)| (*t, *n))
                .partition(|(t, _)| !shielded(t));
            let source = chars.get(s).cloned();
            let controller = source.as_ref().map_or(self.active, |c| c.controller);
            let from = DealtFrom {
                combat: true,
                ..self.object_dealt_from(Some(*s))
            };
            // As much as `deal` would have dealt (CR 614.1a).
            for (to, n) in stopped {
                let amount = self.replaced_damage(source.as_ref(), from, controller, to, n);
                if amount > 0 {
                    self.prevented.push_back(Prevented {
                        source: from.card,
                        to,
                        amount,
                    });
                }
            }
            let hit = self.deal(source.as_ref(), from, controller, &hits);
            if hit.total > 0 {
                dealt_by.push((*s, hit.total));
            }
            for (o, n) in hit.objects {
                *dealt.entry(o).or_insert(0) += n;
                damaged_by.push((o, *s, n));
            }
            // CR 702.164c: combat damage to a player from a creature
            // with toxic gives them its total toxic value in poison
            // counters (CR 702.164b), beside the damage's other results.
            // `deal` reads a source with no characteristics as having no
            // keyword, lifelink nor this.
            // zero: no characteristics, no toxic ability to add up.
            let toxic: u32 = source.as_ref().map_or(0, |c| {
                c.abilities
                    .iter()
                    .map(|a| match a {
                        Ability::Keyword(Keyword::Toxic(n)) => *n,
                        // zero: an ability that isn't toxic adds nothing to its total.
                        _ => 0,
                    })
                    .sum()
            });
            // CR 903.10a: combat damage a commander deals a player counts
            // toward their loss, the card's and not a copy's (CR 903.3).
            let commander = from.card.filter(|c| self.cards[c.0 as usize].commander);
            for (q, n) in hit.players {
                if let Some(c) = commander {
                    *self.commander_damage.entry((q, c)).or_insert(0) += n;
                }
                self.players[q.0 as usize].poison += toxic;
                hit_players.push((*s, controller, q, n));
            }
        }
        // One event for all of it: a creature dealt damage by two at once
        // is dealt it once (CR 510.2).
        if !dealt.is_empty() {
            self.trigger_on(Event::Damaged(dealt));
        }
        // CR 603.2c: "whenever a source deals damage to this creature"
        // is an occurrence for each source.
        for (object, source, amount) in damaged_by {
            self.trigger_on(Event::DamagedBy {
                object,
                by: EventPlayer::ControllerOf(source),
                amount,
            });
        }
        for (source, amount) in dealt_by {
            self.trigger_on(Event::DealtBy {
                source,
                amount,
                combat: true,
            });
        }
        let lost = self
            .lost_together
            .take()
            .expect("opened as the combat damage was dealt");
        for (player, amount) in lost {
            self.trigger_on(Event::LostLife { player, amount });
        }
        let mut struck_players: Vec<ObjectId> = hit_players.iter().map(|(s, ..)| *s).collect();
        struck_players.dedup();
        if !struck_players.is_empty() {
            self.trigger_on(Event::CombatDamagedPlayers(struck_players));
        }
        for (s, controller, player, amount) in hit_players {
            self.trigger_on(Event::DamagedPlayer {
                source: s,
                player,
                amount,
                combat: true,
            });
            self.trigger_on(Event::PlayerDamaged { player, controller });
        }
        if first {
            if let Some(c) = self.combat.as_mut() {
                c.struck.extend(sources);
            }
        }
        self.give_priority(self.active, 0);
    }
}
