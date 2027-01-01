//! Targets (CR 115.1) and triggered abilities: what each ability may
//! target, which abilities an event triggers (CR 603.2) and putting them
//! on the stack (CR 603.3).

use super::*;

impl Game {
    /// Whether a permanent target's predicate holds of `o`, which has
    /// characteristics `c`, for a spell or ability controlled by `p` whose
    /// source is `object`: a status, combat or counters read from the
    /// battlefield, the rest from `c`.
    fn target_pred_holds(
        &self,
        pred: &Pred,
        o: ObjectId,
        c: &Chars,
        p: PlayerId,
        object: Option<ObjectId>,
    ) -> bool {
        match pred {
            Pred::YouControl => c.controller == p,
            // CR 508.1k: an attacking creature, from combat.
            Pred::Attacking => self.battlefield.attacking.contains(&o),
            Pred::AttackingOrBlocking => {
                self.battlefield.attacking.contains(&o) || self.battlefield.blocking.contains(&o)
            }
            Pred::OpponentsControl => c.controller != p,
            Pred::DefendingControls => object.and_then(|o| self.defending(o)) == Some(c.controller),
            // "Another target creature": not the ability's source
            // (CR 113.7), which as it last existed, or as a card
            // that is no permanent, is none of them, as for
            // "any other target" below.
            Pred::Other => object.is_none_or(|s| s != o),
            Pred::Counter(c) => self.has_counter(o, c),
            // CR 110.5: its status, of a permanent on the
            // battlefield, which every object here is.
            Pred::Tapped(t) => self.permanents[&o].tapped == *t,
            // CR 111.6, 109.3: a token or not, which is no
            // characteristic, of the object on the battlefield.
            Pred::Nontoken => !self.battlefield.objects[&o].token,
            Pred::AnyOf(fs) => fs.iter().any(|f| {
                f.0.iter()
                    .all(|pred| self.target_pred_holds(pred, o, c, p, object))
            }),
            other => Filter(vec![other.clone()]).matches_card(c),
        }
    }

    /// Every legal choice for a target slot of a spell or ability `p`
    /// controls (CR 115.1, 115.4): players still in the game, and
    /// permanents. Nothing on the engine's battlefield has hexproof, shroud
    /// or protection, which are refused as they are read.
    /// `object` is the source's permanent, if it is one: "defending player"
    /// is the player it is attacking (CR 508.5).
    /// `x` is what a target "with mana value X" compares with.
    pub(super) fn legal_targets(
        &self,
        spec: &TargetSpec,
        p: PlayerId,
        source: Option<&Chars>,
        object: Option<ObjectId>,
        x: TargetX,
    ) -> Vec<Target> {
        // CR 115.4, 702.11c: a player with hexproof can't be the target
        // of an opponent's spell or ability; CR 702.18a: one with shroud
        // can't be anyone's.
        let players = || {
            (0..self.players.len())
                .map(|q| PlayerId(q as u8))
                .filter(|q| {
                    !self.player(*q).left
                        && (*q == p || !self.you_have(*q, ForYou::Hexproof))
                        && !self.you_have(*q, ForYou::Shroud)
                })
        };
        // CR 702.16b: not a permanent with protection from the source;
        // CR 702.18a, 702.11b: nor one with shroud, nor with hexproof
        // unless its controller's.
        let permanents = |f: &dyn Fn(ObjectId, &Chars) -> bool| -> Vec<Target> {
            self.characteristics()
                .into_iter()
                .filter(|(o, c)| {
                    f(*o, c)
                        && !source.is_some_and(|s| c.protected_from(s))
                        && !c.has(Keyword::Shroud)
                        && !(c.has(Keyword::Hexproof) && c.controller != p)
                })
                .map(|(o, _)| Target::Object(o))
                .collect()
        };
        match spec {
            TargetSpec::Player { opponent } => players()
                .filter(|q| !opponent || *q != p)
                .map(Target::Player)
                .collect(),
            TargetSpec::Permanent(filter) => permanents(&|o, c| {
                filter
                    .0
                    .iter()
                    .all(|pred| self.target_pred_holds(pred, o, c, p, object))
            }),
            TargetSpec::PermanentManaValueX { filter, cmp } => {
                let filter = match x {
                    TargetX::Unannounced => filter.clone(),
                    TargetX::Set(Some(x)) => {
                        let mut f = filter.clone();
                        f.0.push(Pred::ManaValue(*cmp, x));
                        f
                    }
                    // An X no cost set: 0 for an {X} spell cast without
                    // paying it (CR 107.3b), which the engine doesn't
                    // set yet, refused as `amount`'s X is.
                    TargetX::Set(None) => {
                        self.unknowable
                            .borrow_mut()
                            .get_or_insert_with(|| Rejected::Refused {
                                card: "a spell or ability".into(),
                                refusal: Unrunnable::new(
                                    "a target with mana value X no cost set",
                                    "reads an X that no cost it was cast for set",
                                ),
                            });
                        return Vec::new();
                    }
                };
                self.legal_targets(&TargetSpec::Permanent(filter), p, source, object, x)
            }
            TargetSpec::Any => players()
                .map(Target::Player)
                .chain(permanents(&|_, c| {
                    c.is(CardType::Creature)
                        || c.is(CardType::Planeswalker)
                        || c.is(CardType::Battle)
                }))
                .collect(),
            // CR 115.4: "any other target" is one of those but the
            // ability's source. A source that isn't a permanent, or has
            // left the battlefield, is none of them.
            TargetSpec::AnyOther => self
                .legal_targets(&TargetSpec::Any, p, source, object, x)
                .into_iter()
                .filter(|t| object.is_none_or(|s| *t != Target::Object(s)))
                .collect(),
            TargetSpec::PlayerOrPlaneswalker => players()
                .map(Target::Player)
                .chain(permanents(&|_, c| c.is(CardType::Planeswalker)))
                .collect(),
            // CR 115.5: a spell can't target itself, and the one whose
            // mode or targets are being chosen is on top of the stack.
            TargetSpec::Spell(filter) => {
                let casting = match &self.waiting {
                    Waiting::Targets {
                        card,
                        choosing: Choosing::Spell { .. },
                        ..
                    }
                    | Waiting::Mode { card, .. } => Some(*card),
                    _ => None,
                };
                self.stack
                    .iter()
                    .filter_map(|o| match o {
                        StackObject::Spell { card, .. }
                            if Some(*card) != casting
                                && self.spell_chars(*card).is_some_and(|c| filter.matches(&c)) =>
                        {
                            Some(Target::Spell(*card))
                        }
                        _ => None,
                    })
                    .collect()
            }
            // As `Spell`, of a spell with one target slot that holds one.
            TargetSpec::SpellWithSingleTarget(filter) => self
                .legal_targets(&TargetSpec::Spell(filter.clone()), p, source, object, x)
                .into_iter()
                .filter(|t| {
                    self.stack.iter().any(|o| {
                        matches!(o, StackObject::Spell { card, targets, .. }
                            if Target::Spell(*card) == *t
                                && matches!(targets.as_slice(), [only] if *only != Target::Nothing))
                    })
                })
                .collect(),
            // CR 115.5: an ability choosing its targets is on the stack
            // already, and can't be its own.
            TargetSpec::Ability {
                activated,
                triggered,
            } => {
                let choosing = match &self.waiting {
                    Waiting::Targets {
                        choosing: Choosing::Ability { .. },
                        ..
                    } => match self.stack.back() {
                        Some(StackObject::Ability { seq, .. }) => Some(*seq),
                        _ => None,
                    },
                    _ => None,
                };
                self.stack
                    .iter()
                    .filter_map(|o| match o {
                        StackObject::Ability { seq, .. } if *activated => Some(*seq),
                        StackObject::Trigger { seq, .. } | StackObject::Speed { seq, .. }
                            if *triggered =>
                        {
                            Some(*seq)
                        }
                        _ => None,
                    })
                    .filter(|seq| Some(*seq) != choosing)
                    .map(Target::Ability)
                    .collect()
            }
            TargetSpec::GraveyardCard { filter, whose } => {
                // CR 508.5: the player its source attacked. A source never
                // declared as an attacker names none, which isn't read.
                let defending = match whose {
                    lower::Graveyards::Defending => match object.and_then(|o| self.defending(o)) {
                        Some(d) => Some(d),
                        None => {
                            self.unknowable.borrow_mut().get_or_insert_with(|| {
                                    Rejected::Refused {
                                        card: object
                                            .and_then(|o| self.permanents.get(&o))
                                            .and_then(|o| self.card(o.card))
                                            .map_or("a spell or ability".into(), |c| {
                                                c.name.clone()
                                            }),
                                        refusal: Unrunnable::new(
                                            "defending player's graveyard of a source that never attacked",
                                            "targets a card in the graveyard of a defending player its source names none of",
                                        ),
                                    }
                                });
                            return Vec::new();
                        }
                    },
                    lower::Graveyards::Of(_) => None,
                };
                let cards: Vec<CardId> = (0..self.players.len())
                    .map(|q| PlayerId(q as u8))
                    .filter(|q| match whose {
                        lower::Graveyards::Of(lower::Whose::Yours) => *q == p,
                        lower::Graveyards::Of(lower::Whose::Opponents) => *q != p,
                        lower::Graveyards::Of(lower::Whose::Each) => true,
                        lower::Graveyards::Defending => Some(*q) == defending,
                    })
                    .flat_map(|q| self.player(q).graveyard.iter().copied())
                    .collect();
                let legal: Vec<Target> = cards
                    .iter()
                    .copied()
                    .filter(|c| {
                        self.known(*c)
                            .and_then(|k| k.printed.as_ref())
                            .is_some_and(|ch| filter.matches(ch))
                    })
                    .map(Target::Card)
                    .collect();
                // With none it can see, whether there is a target at all
                // (CR 601.2c, 603.3d) turns on what a hidden one is.
                if legal.is_empty() {
                    self.unread(
                        cards,
                        "a spell or ability",
                        "a target card in a graveyard no one named",
                    );
                }
                legal
            }
            // Every graveyard's: whose it must be is the answer's other
            // slot (`coheres`).
            TargetSpec::GraveyardCardOf { filter, .. } => {
                let cards: Vec<CardId> = (0..self.players.len())
                    .flat_map(|q| self.players[q].graveyard.iter().copied())
                    .collect();
                let legal: Vec<Target> = cards
                    .iter()
                    .copied()
                    .filter(|c| {
                        self.known(*c)
                            .and_then(|k| k.printed.as_ref())
                            .is_some_and(|ch| filter.matches(ch))
                    })
                    .map(Target::Card)
                    .collect();
                if legal.is_empty() {
                    self.unread(
                        cards,
                        "a spell or ability",
                        "a target card in a graveyard no one named",
                    );
                }
                legal
            }
            TargetSpec::UpToOne(spec) => {
                let mut legal = self.legal_targets(spec, p, source, object, x);
                legal.push(Target::Nothing);
                legal
            }
            // Which others its word's slots hold is `coheres`'s.
            TargetSpec::OfWord { spec, .. } => self.legal_targets(spec, p, source, object, x),
        }
    }

    /// The slots and damage of the instruction dividing damage among the
    /// targets of `spell` on the stack, if it has one.
    pub(super) fn divides(&self, spell: CardId) -> Option<(Vec<usize>, u32)> {
        let (mode, via) = self.stack.iter().rev().find_map(|o| match o {
            StackObject::Spell {
                card, mode, via, ..
            } if *card == spell => Some((*mode, *via)),
            _ => None,
        })?;
        let program = self.runs_of(spell).spell_program(mode, via)?;
        // One at most (`lower`'s `Scope::divides`), modes joined too.
        program.effects.iter().find_map(|e| match e {
            Effect::DamageDivided { slots, n } => Some((slots.clone(), *n)),
            _ => None,
        })
    }

    /// The targets chosen in `slots` for the spell on top of the stack,
    /// in slot order, those left empty aside.
    pub(super) fn divided_among(&self, slots: &[usize]) -> Vec<Target> {
        let Some(StackObject::Spell { targets, .. }) = self.stack.back() else {
            return Vec::new();
        };
        slots
            .iter()
            .filter_map(|s| targets.get(*s))
            .filter(|t| **t != Target::Nothing)
            .copied()
            .collect()
    }

    /// Records `amounts`, one for each target chosen in `slots` in order,
    /// as `spell`'s division, by slot.
    pub(super) fn divide(&mut self, spell: CardId, slots: &[usize], amounts: &[u32]) {
        let targets = match self.stack.back() {
            Some(StackObject::Spell { targets, .. }) => targets.clone(),
            _ => unreachable!("the spell is on top"),
        };
        let mut amounts = amounts.iter();
        let by_slot = slots
            .iter()
            .map(|s| match targets.get(*s) {
                Some(Target::Nothing) | None => 0,
                Some(_) => *amounts.next().expect("an amount for each target"),
            })
            .collect();
        self.divided.insert(spell, by_slot);
    }

    /// What no one slot's legal targets say: a card "from their
    /// graveyard" is in the graveyard of the player chosen for "target
    /// player", and the slots of one word "target" hold no object twice
    /// (CR 601.2c).
    pub(super) fn coheres(&self, slots: &[TargetSpec], chosen: &[Target]) -> bool {
        // CR 601.2c: an object chosen once for each word "target".
        let of_word = |s: &TargetSpec| match s {
            TargetSpec::OfWord { word, .. } => Some(*word),
            TargetSpec::UpToOne(inner) => match &**inner {
                TargetSpec::OfWord { word, .. } => Some(*word),
                _ => None,
            },
            _ => None,
        };
        let twice = slots.iter().zip(chosen).enumerate().any(|(k, (s, t))| {
            *t != Target::Nothing
                && of_word(s).is_some_and(|w| {
                    slots[..k]
                        .iter()
                        .zip(chosen)
                        .any(|(s2, t2)| of_word(s2) == Some(w) && t2 == t)
                })
        });
        if twice {
            return false;
        }
        let of = |s: &TargetSpec| match s {
            TargetSpec::GraveyardCardOf { player, word, .. } => Some((*player, *word)),
            TargetSpec::UpToOne(inner) => match &**inner {
                TargetSpec::GraveyardCardOf { player, word, .. } => Some((*player, *word)),
                _ => None,
            },
            _ => None,
        };
        slots.iter().zip(chosen).enumerate().all(|(k, (s, t))| {
            let Some((player, word)) = of(s) else {
                return true;
            };
            let Target::Card(c) = t else {
                return true;
            };
            let theirs = match chosen.get(player) {
                Some(Target::Player(q)) => self.player(*q).graveyard.contains(c),
                _ => false,
            };
            let again = slots[..k]
                .iter()
                .zip(chosen)
                .any(|(s2, t2)| of(s2).is_some_and(|(_, w)| w == word) && t2 == t);
            theirs && !again
        })
    }

    /// CR 702.179d: the active player's speed's own ability triggers as
    /// an opponent of theirs loses life, once each turn, and only if their
    /// speed is less than 4 (an intervening "if", CR 603.4).
    fn speed_triggers(&mut self, loser: PlayerId) {
        let you = self.active;
        let turn = self.turn;
        let player = self.player(you);
        if player.speed.is_some_and(|s| s < 4)
            && player.speed_triggered != Some(turn)
            && self.opponents_in_game(you).contains(&loser)
        {
            self.players[you.0 as usize].speed_triggered = Some(turn);
            self.speed_pending = Some(you);
        }
    }

    /// CR 603.3b: the triggered abilities waiting, the active player's
    /// first, then each other player's in turn order, each player's in the
    /// order they choose. Whether any went on the stack, or the game now
    /// waits on a choice.
    pub(super) fn put_triggers(&mut self, then: PlayerId) -> Put {
        let mut put = Put::Nothing;
        let n = self.players.len();
        for k in 0..n {
            let p = PlayerId(((self.active.0 as usize + k) % n) as u8);
            if self.speed_pending == Some(p) {
                // CR 603.3b: its controller would put it in order among
                // their others, and an order needs a source to name.
                if self.pending.iter().any(|t| t.controller == p) {
                    self.halted.get_or_insert(Rejected::Refused {
                        card: "a player's speed".into(),
                        refusal: Unrunnable::new(
                            "speed's trigger beside another",
                            "the game can't order speed's triggered ability among a player's others yet",
                        ),
                    });
                    return Put::Nothing;
                }
                self.speed_pending = None;
                self.abilities += 1;
                self.stack.push_back(StackObject::Speed {
                    controller: p,
                    seq: self.abilities,
                });
                put = Put::Some;
            }
            loop {
                let mine: Vec<Pending> = self
                    .pending
                    .iter()
                    .filter(|t| t.controller == p)
                    .copied()
                    .collect();
                let Some(first) = mine.first().copied() else {
                    break;
                };
                if mine.len() > 1 && !first.ordered {
                    self.pending.keep(|t| t.controller != p);
                    self.waiting = Waiting::Order {
                        player: p,
                        pending: mine,
                        then,
                    };
                    return Put::Waiting;
                }
                let at = self
                    .pending
                    .iter()
                    .position(|t| *t == first)
                    .expect("pending");
                self.pending.remove(at);
                // CR 603.3c, 700.2b: a modal one's mode is announced first,
                // one whose targets can't be chosen can't be; with none
                // it is removed from the stack.
                if let TriggerOf::Printed(side, n) = first.ability {
                    if self.face_runs(first.source, side).triggered[&n]
                        .modes
                        .is_some()
                    {
                        if self.choosable_trigger_modes(&first).is_empty() {
                            continue;
                        }
                        self.waiting = Waiting::TriggerMode {
                            pending: first,
                            then,
                        };
                        return Put::Waiting;
                    }
                }
                let slots = self
                    .program(Instructions::Triggered(first.source, first.ability))
                    .targets
                    .clone();
                if slots.is_empty() {
                    let warded = match first.ability {
                        TriggerOf::Ward(k) => vec![self.wards[k as usize].1],
                        _ => Vec::new(),
                    };
                    self.push_trigger(first, warded);
                    put = Put::Some;
                    continue;
                }
                // CR 603.3d: one with a target slot nothing can fill is
                // removed from the stack.
                let source = self.source_chars(first.source, first.object);
                if slots.iter().any(|s| {
                    self.legal_targets(
                        s,
                        first.controller,
                        source.as_ref(),
                        first.object,
                        TargetX::Set(None),
                    )
                    .is_empty()
                }) {
                    continue;
                }
                self.waiting = Waiting::Targets {
                    player: first.controller,
                    card: first.source,
                    slots,
                    choosing: Choosing::Trigger {
                        pending: first,
                        then,
                    },
                };
                return Put::Waiting;
            }
        }
        put
    }

    pub(super) fn push_trigger(&mut self, t: Pending, targets: Vec<Target>) {
        self.abilities += 1;
        self.stack.push_back(StackObject::Trigger {
            source: t.source,
            object: t.object,
            ability: t.ability,
            controller: t.controller,
            targets,
            triggering: t.triggering,
            amount: t.amount,
            player: t.player,
            exiled: t.exiled,
            seq: self.abilities,
        });
        self.became_targets();
    }

    /// CR 702.21a: the spell or ability just put on the stack, its targets
    /// chosen, becomes the target of each permanent it targets, and each
    /// ward of one an opponent of its controller controls triggers. Ward's
    /// "counter that spell or ability" needs no target, so the warded
    /// spell or ability is put in its slot as it is made.
    pub(super) fn became_targets(&mut self) {
        if let Some(k) = self.stack.len().checked_sub(1) {
            self.became_targets_of(k);
        }
    }

    /// As `became_targets`, of the spell or ability `k`th on the stack.
    pub(super) fn became_targets_of(&mut self, k: usize) {
        let Some(top) = self.stack.get(k) else {
            return;
        };
        let (of, controller, targets) = match top {
            StackObject::Spell {
                card,
                controller,
                targets,
                ..
            } => (Target::Spell(*card), *controller, targets.clone()),
            StackObject::Ability {
                seq,
                controller,
                targets,
                ..
            }
            | StackObject::Trigger {
                seq,
                controller,
                targets,
                ..
            } => (Target::Ability(*seq), *controller, targets.clone()),
            // Speed's ability has no targets (CR 702.179d).
            StackObject::Speed { .. } => return,
        };
        // An object targeted in two slots of one spell or ability became
        // a target in one event, so it triggers once (CR 603.2c), as the
        // rulings on ward and heroic have it.
        let mut seen = BTreeSet::new();
        let targeted: Vec<ObjectId> = targets
            .iter()
            .filter_map(|t| match t {
                Target::Object(o) => Some(*o),
                _ => None,
            })
            .filter(|o| seen.insert(*o))
            .collect();
        for o in &targeted {
            self.trigger_on(Event::BecameTarget {
                object: *o,
                spell: matches!(of, Target::Spell(_)),
                controller,
            });
        }
        let all = self.characteristics();
        for o in targeted {
            let Some(c) = all.get(&o) else { continue };
            if c.controller == controller {
                continue;
            }
            for a in &c.abilities {
                let Ability::Keyword(Keyword::Ward(cost)) = a else {
                    continue;
                };
                let otherwise = vec![Effect::Counter(0)];
                let unless = match *cost {
                    WardCost::Mana(n) => Effect::Unless {
                        who: Who::EventPlayer,
                        cost: lower::UnlessCost::Mana(ManaCost {
                            generic: n,
                            shards: Vec::new(),
                        }),
                        otherwise,
                    },
                    WardCost::Life(n) => Effect::UnlessLife {
                        who: Who::EventPlayer,
                        life: lower::Amount::N(n),
                        otherwise,
                    },
                    // CR 702.21b: the power as the ward resolves, the
                    // permanent's own, as it last existed if it is gone
                    // (CR 608.2h).
                    WardCost::LifeEqualToPower => Effect::UnlessLife {
                        who: Who::EventPlayer,
                        life: lower::Amount::PowerOf(Obj::Itself),
                        otherwise,
                    },
                    // CR 701.9b: any card of their hand they choose.
                    WardCost::DiscardACard => Effect::Unless {
                        who: Who::EventPlayer,
                        cost: lower::UnlessCost::Discard(lower::CardFilter(
                            vec![Filter::default()],
                        )),
                        otherwise,
                    },
                };
                self.wards.push_back((
                    Program {
                        targets: Vec::new(),
                        effects: vec![unless],
                    },
                    of,
                ));
                self.pending.push_back(Pending {
                    source: self.permanents[&o].card,
                    object: Some(o),
                    ability: TriggerOf::Ward(self.wards.len() as u32 - 1),
                    controller: c.controller,
                    triggering: None,
                    amount: None,
                    player: Some(EventPlayer::Is(controller)),
                    ordered: false,
                    exiled: None,
                });
            }
        }
    }

    /// The players still to choose, in APNAP order, while an "each player
    /// discards" instruction waits on them (CR 101.4).
    pub fn each_discarding(&self) -> Option<Vec<PlayerId>> {
        match &self.waiting {
            Waiting::EachDiscards { choosers, .. } => {
                Some(choosers.iter().map(|(q, _)| *q).collect())
            }
            _ => None,
        }
    }

    /// The card whose spell or ability is resolving and waits on a choice
    /// its instructions ask for, if any.
    pub fn resolving(&self) -> Option<CardId> {
        let at = match &self.waiting {
            Waiting::Discard {
                then: Some((at, _)),
                ..
            }
            | Waiting::ChooseFromHand { resume: at, .. }
            | Waiting::ExileFromHand { resume: at, .. }
            | Waiting::EachDiscards { resume: at, .. }
            | Waiting::UntapUpTo { resume: at, .. }
            | Waiting::Blight { resume: at, .. }
            | Waiting::TopOrBottom { resume: at, .. }
            | Waiting::Scry { resume: at, .. }
            | Waiting::Surveil { resume: at, .. }
            | Waiting::Search { resume: at, .. }
            | Waiting::May { at, .. }
            | Waiting::Reveal { resume: at, .. }
            | Waiting::RevealUntil { resume: at, .. }
            | Waiting::SeparatePiles { resume: at, .. }
            | Waiting::ChoosePile { resume: at, .. }
            | Waiting::ChooseAmong { resume: at, .. }
            | Waiting::ChooseMatching { resume: at, .. }
            | Waiting::ExileOnePerType { resume: at, .. }
            | Waiting::Arrange { resume: at, .. }
            | Waiting::PutFromHand { resume: at, .. }
            | Waiting::ChooseMana { resume: at, .. }
            | Waiting::PayUnless { at, .. }
            | Waiting::DiscardUnless { at, .. }
            | Waiting::SacrificeUnless { at, .. }
            | Waiting::ReturnUnless { at, .. }
            | Waiting::PayLifeOr { at, .. }
            | Waiting::ChooseName { resume: at, .. }
            | Waiting::FromOutside { resume: at, .. }
            | Waiting::ChooseColor { resume: at, .. }
            | Waiting::ChooseDamageSource { resume: at, .. }
            | Waiting::CollectEvidence { resume: at, .. }
            | Waiting::ChangeTarget { resume: at, .. }
            | Waiting::SearchNamed { resume: at, .. }
            | Waiting::Sacrifice {
                then:
                    AfterSacrifice::Resolving(at)
                    | AfterSacrifice::Binding(at, _)
                    | AfterSacrifice::Each(at),
                ..
            } => at,
            Waiting::ReturnToHand {
                then: AfterReturn::Resolving(at),
                ..
            } => &**at,
            _ => return None,
        };
        Some(at.what.card())
    }

    /// The creatures attacking, and whom (CR 506.3).
    pub fn attacks(&self) -> Vec<(ObjectId, PlayerId)> {
        self.combat
            .as_ref()
            .map(|c| c.attackers.iter().map(|(a, d)| (*a, *d)).collect())
            .unwrap_or_default()
    }

    /// The creatures blocking, and what each blocks.
    pub fn blocks(&self) -> Vec<(ObjectId, ObjectId)> {
        self.combat
            .as_ref()
            .map(|c| c.blockers.iter().map(|(b, a)| (*b, *a)).collect())
            .unwrap_or_default()
    }

    /// The card whose spell or ability most recently finished resolving.
    pub fn last_resolved(&self) -> Option<CardId> {
        self.last_resolved
    }

    /// Every card whose spell or ability left the stack this game with
    /// every target illegal (CR 608.2b, 608.3b), in order.
    pub fn fizzled(&self) -> &Vector<CardId> {
        &self.fizzled
    }

    /// The permanents' cards a stun counter came off this turn instead of
    /// untapping (CR 122.1d), and their controllers, in order.
    pub fn unstunned(&self) -> &Vector<(PlayerId, CardId)> {
        &self.unstunned
    }

    /// The triggered abilities waiting to be put on the stack.
    pub fn pending(&self) -> &Vector<Pending> {
        &self.pending
    }

    /// Each triggered ability on the battlefield waiting for what
    /// happened triggers (CR 603.2): an enters ability whose filter the
    /// permanent matches, its own included (CR 603.6a); an attacks ability
    /// for each attacker it matches (CR 508.3a), and exalted for one that
    /// attacks alone (CR 506.5); prowess for its controller's spell.
    pub(super) fn trigger_on(&mut self, event: Event) {
        if let Event::LostLife { player, .. } = event {
            self.speed_triggers(player);
        }
        let all = self.characteristics();
        if let Event::Entered(id) = &event {
            if let Some(c) = all.get(id) {
                self.arrived_this_turn.push_back((*id, c.clone()));
            }
        }
        if let Event::CountersPut {
            object,
            by,
            counters,
        } = &event
        {
            match all.get(object) {
                Some(c) => self.counters_this_turn.push_back((
                    *by,
                    *object,
                    c.clone(),
                    counters.iter().map(|(k, _)| k.clone()).collect(),
                )),
                None => {
                    self.halted.get_or_insert(Rejected::Refused {
                        card: "a permanent".to_string(),
                        refusal: Unrunnable::new(
                            "counters put on a permanent gone from the battlefield",
                            "counters were put on a permanent that left before the event \
                             was seen, so what they were put on this turn is unknown",
                        ),
                    });
                }
            }
        }
        let mut triggered = Vec::new();
        for (src, chars) in &all {
            let card = self.permanents[src].card;
            let Some(runs) = self.known(card).and_then(|k| k.runs.as_ref().ok()) else {
                continue;
            };
            let seen = |id: ObjectId| Seen {
                id,
                chars: &all[&id],
                source: *src,
                source_chars: chars,
                source_attached_to: self.battlefield.objects[src].attached_to,
                source_chosen: self.battlefield.objects[src].chosen_type.as_ref(),
                token: self.battlefield.objects[&id].token,
                counters: &self.battlefield.objects[&id].counters,
                tapped: self.permanents.get(&id).map(|p| p.tapped),
                attacking: self.battlefield.attacking.contains(&id),
                blocking: self.battlefield.blocking.contains(&id),
                source_defending: self.defending(*src),
            };
            // Its own triggered abilities, and those another permanent's
            // static grants it (CR 113.10, 613.1f), whose text is the
            // granter's.
            let printed = runs
                .triggered
                .iter()
                .filter(|(n, t)| {
                    chars.abilities.contains(&Ability::Unread(**n))
                        && !t.from_graveyard()
                        && !t.from_exile()
                })
                .map(|(n, t)| (TriggerOf::Printed(self.printed_up(card), *n), t));
            let granted = chars.abilities.iter().filter_map(|a| {
                let Ability::Granted { from, n } = a else {
                    return None;
                };
                // A quoted ability is granted only by a permanent (a
                // graveyard static granting one is refused,
                // `lower::graveyard_static`), and `reads` refuses a card granting
                // anything but a mana, triggered or activated ability, so
                // one not among `granted_triggered` triggers on nothing.
                let by = self.permanents.get(from)?.card;
                let t = self
                    .known(by)?
                    .runs
                    .as_ref()
                    .ok()?
                    .granted_triggered
                    .get(n)?;
                Some((TriggerOf::Granted(by, self.printed_up(by), *n), t))
            });
            let abilities: Vec<(TriggerOf, &Triggered)> = printed.chain(granted).collect();
            for (ability, t) in abilities {
                let fired = |e: &TriggerEvent| -> Vec<(Option<ObjectId>, Option<u32>)> {
                    match (e, &event) {
                        (TriggerEvent::DealtDamage(f), Event::Damaged(hit)) => hit
                            .iter()
                            .filter(|(id, _)| all.contains_key(*id) && f.matches(&seen(**id)))
                            .map(|(id, n)| (Some(*id), Some(*n)))
                            .collect(),
                        (
                            TriggerEvent::DamagedBySource(f),
                            Event::DamagedBy { object, amount, .. },
                        ) => (all.contains_key(object) && f.matches(&seen(*object)))
                            .then_some((Some(*object), Some(*amount)))
                            .into_iter()
                            .collect(),
                        (
                            TriggerEvent::OneOrMoreDealCombatDamageToPlayer(f),
                            Event::CombatDamagedPlayers(sources),
                        ) => sources
                            .iter()
                            .any(|s| all.contains_key(s) && f.matches(&seen(*s)))
                            .then_some((None, None))
                            .into_iter()
                            .collect(),
                        (
                            TriggerEvent::DealsDamageToPlayer {
                                what,
                                combat,
                                opponent,
                            },
                            Event::DamagedPlayer {
                                source,
                                player,
                                amount,
                                combat: c,
                            },
                        ) if all.contains_key(source)
                            && (*c || !combat)
                            && (!opponent || *player != chars.controller) =>
                        {
                            // CR 603.2c: an occurrence for each player the
                            // source dealt damage, "that many" being how much.
                            what.matches(&seen(*source))
                                .then_some((Some(*source), Some(*amount)))
                                .into_iter()
                                .collect()
                        }
                        (
                            TriggerEvent::DealsDamage { filter: f, combat },
                            Event::DealtBy {
                                source,
                                amount,
                                combat: c,
                            },
                        ) => ((*c || !combat)
                            && all.contains_key(source)
                            && f.matches(&seen(*source)))
                        .then_some((Some(*source), Some(*amount)))
                        .into_iter()
                        .collect(),
                        (TriggerEvent::TransformsInto(f), Event::Transformed(id))
                        | (TriggerEvent::TurnedFaceUp(f), Event::TurnedFaceUp(id)) => f
                            .matches(&seen(*id))
                            .then_some((Some(*id), None))
                            .into_iter()
                            .collect(),
                        (TriggerEvent::Dies(f), Event::Died(id))
                        | (TriggerEvent::DiesAtOnce(f), Event::Died(id)) => {
                            let dead = |y: ObjectId| {
                                let l = &self.last_known[&y];
                                f.matches(&Seen {
                                    id: y,
                                    chars: &l.chars,
                                    source: *src,
                                    source_chars: chars,
                                    source_attached_to: self.battlefield.objects[src].attached_to,
                                    source_chosen: self.battlefield.objects[src]
                                        .chosen_type
                                        .as_ref(),
                                    token: l.token,
                                    counters: &l.counters,
                                    tapped: None,
                                    attacking: false,
                                    blocking: false,
                                    source_defending: self.defending(*src),
                                })
                            };
                            // CR 603.2c: "one or more" fires once for the
                            // event, on the first of it the filter matches.
                            let once = !matches!(e, TriggerEvent::DiesAtOnce(_))
                                || self
                                    .died_together
                                    .iter()
                                    .find(|y| dead(**y))
                                    .is_none_or(|y| y == id);
                            // One creature's dying names it, read as it
                            // last existed (CR 608.2h); "one or more" names
                            // none.
                            let named = matches!(e, TriggerEvent::Dies(_)).then_some(*id);
                            (dead(*id) && once)
                                .then_some((named, None))
                                .into_iter()
                                .collect()
                        }
                        // CR 701.21a: its controller as it last existed
                        // sacrificed it.
                        (TriggerEvent::Sacrificed { by, what }, Event::Sacrificed(id)) => {
                            let l = &self.last_known[id];
                            (sacrificed_by(*by, l.chars.controller, chars.controller)
                                && what.matches(&Seen {
                                    id: *id,
                                    chars: &l.chars,
                                    source: *src,
                                    source_chars: chars,
                                    source_attached_to: self.battlefield.objects[src].attached_to,
                                    source_chosen: self.battlefield.objects[src]
                                        .chosen_type
                                        .as_ref(),
                                    token: l.token,
                                    counters: &l.counters,
                                    tapped: None,
                                    attacking: false,
                                    blocking: false,
                                    source_defending: self.defending(*src),
                                }))
                            .then_some((None, None))
                            .into_iter()
                            .collect()
                        }
                        (TriggerEvent::Begins { step, whose }, Event::Begins(s)) => {
                            let mine = chars.controller == self.active;
                            let holds = match whose {
                                lower::Whose::Yours => mine,
                                lower::Whose::Each => true,
                                lower::Whose::Opponents => !mine,
                            };
                            (step == s && holds)
                                .then_some((None, None))
                                .into_iter()
                                .collect()
                        }
                        (TriggerEvent::Enters(f), Event::Entered(id)) => f
                            .matches(&seen(*id))
                            .then_some((Some(*id), None))
                            .into_iter()
                            .collect(),
                        (TriggerEvent::Exerted(f), Event::Exerted(ids))
                        | (TriggerEvent::Attacks(f), Event::Attacked(ids)) => ids
                            .iter()
                            .filter(|id| f.matches(&seen(**id)))
                            .map(|id| (Some(*id), None))
                            .collect(),
                        (TriggerEvent::AttacksWith { filter, n }, Event::Attacked(ids)) => {
                            let with = ids
                                .iter()
                                .filter(|id| {
                                    all.get(id)
                                        .is_some_and(|c| c.controller == chars.controller)
                                        && filter.matches(&seen(**id))
                                })
                                .count();
                            (with >= *n as usize)
                                .then_some((None, None))
                                .into_iter()
                                .collect()
                        }
                        // CR 702.149a: power as the layers have it now.
                        (TriggerEvent::AttacksBeside { filter, n }, Event::Attacked(ids)) => {
                            let others = ids
                                .iter()
                                .filter(|id| *id != src && filter.matches(&seen(**id)))
                                .count();
                            (ids.contains(src) && others >= *n as usize)
                                .then_some((None, None))
                                .into_iter()
                                .collect()
                        }
                        (TriggerEvent::Trains, Event::Attacked(ids)) => {
                            let power = |id: &ObjectId| {
                                all.get(id).and_then(|c| c.pt).map_or(i32::MIN, |p| p.power)
                            };
                            let mine = power(src);
                            (ids.contains(src)
                                && ids.iter().any(|id| id != src && power(id) > mine))
                            .then_some((None, None))
                            .into_iter()
                            .collect()
                        }
                        (TriggerEvent::AttacksAlone(f), Event::Attacked(ids)) => {
                            match ids.as_slice() {
                                [id] if f.matches(&seen(*id)) => vec![(Some(*id), None)],
                                _ => vec![],
                            }
                        }
                        (
                            TriggerEvent::YourSourceDamages { opponent },
                            Event::PlayerDamaged { player, controller },
                        ) => (*controller == chars.controller
                            && (!opponent || *player != chars.controller))
                            .then_some((None, None))
                            .into_iter()
                            .collect(),
                        (
                            TriggerEvent::BecomesTarget {
                                filter: f,
                                spell,
                                by_opponent,
                            },
                            Event::BecameTarget {
                                object: id,
                                spell: by_spell,
                                controller,
                            },
                        ) => ((!spell || *by_spell)
                            && (!by_opponent || *controller != chars.controller)
                            && all.contains_key(id)
                            && f.matches(&seen(*id)))
                        .then_some((Some(*id), None))
                        .into_iter()
                        .collect(),
                        // CR 715.2b, 715.2c: once for each chapter whose
                        // number the counters on it reached.
                        (
                            TriggerEvent::Chapters(ns),
                            Event::LoreCounters {
                                object,
                                before,
                                after,
                            },
                        ) if object == src => ns
                            .iter()
                            .filter(|n| before < *n && after >= *n)
                            .map(|_| (None, None))
                            .collect(),
                        // CR 122.6, 603.2c: "a counter" once for each
                        // counter of the kind, "one or more" once.
                        (
                            TriggerEvent::CountersPut {
                                by,
                                counter,
                                on,
                                at_once,
                            },
                            Event::CountersPut {
                                object,
                                by: putter,
                                counters,
                            },
                        ) => {
                            let who = match by {
                                lower::CastBy::Anyone => true,
                                lower::CastBy::You => *putter == chars.controller,
                                lower::CastBy::Opponents => *putter != chars.controller,
                            };
                            let n: u32 = counters
                                .iter()
                                .filter(|(k, _)| counter.as_ref().is_none_or(|c| c == k))
                                .map(|(_, n)| n)
                                .sum();
                            let times = if *at_once { n.min(1) } else { n };
                            if who && all.contains_key(object) && on.matches(&seen(*object)) {
                                (0..times).map(|_| (Some(*object), None)).collect()
                            } else {
                                vec![]
                            }
                        }
                        (TriggerEvent::BecomesTapped(f), Event::BecameTapped(id))
                        | (TriggerEvent::TappedForMana(f), Event::TappedForMana(id)) => f
                            .matches(&seen(*id))
                            .then_some((Some(*id), None))
                            .into_iter()
                            .collect(),
                        (
                            TriggerEvent::Discards { by, cards }
                            | TriggerEvent::Cycles { by, cards },
                            Event::Discarded {
                                player: q,
                                card,
                                cycled,
                            },
                        ) if *cycled || matches!(e, TriggerEvent::Discards { .. }) => {
                            let who = match by {
                                lower::CastBy::Anyone => true,
                                lower::CastBy::You => *q == chars.controller,
                                lower::CastBy::Opponents => *q != chars.controller,
                            };
                            // Whose discard it is is asked first: an
                            // unknown card another player discards asks
                            // nothing of the filter.
                            let matches = who
                                && match self.known(*card).and_then(|k| k.printed.as_ref()) {
                                    Some(c) => cards.matches(c),
                                    // Any card at all asks nothing of it.
                                    None if cards.0 == [crate::model::Filter::default()] => true,
                                    None => {
                                        self.unknowable.borrow_mut().get_or_insert_with(|| {
                                            Rejected::Refused {
                                            card: self
                                                .face_name(*card)
                                                .unwrap_or("a card")
                                                .to_string(),
                                            refusal: Unrunnable::new(
                                                "a discarded card the engine can't read",
                                                "a card was discarded whose characteristics the \
                                                 engine doesn't know, and a triggered ability asks \
                                                 what kind of card it is",
                                            ),
                                        }
                                        });
                                        false
                                    }
                                };
                            matches.then_some((None, None)).into_iter().collect()
                        }
                        (
                            TriggerEvent::LeftGraveyard { cards, at_once },
                            Event::LeftGraveyard {
                                player,
                                cards: left,
                            },
                        ) if *player == chars.controller => {
                            let mut matched = 0;
                            for card in left {
                                let matches = match self
                                    .known(*card)
                                    .and_then(|k| k.printed.as_ref())
                                {
                                    Some(c) => cards.matches(c),
                                    // Any card at all asks nothing of it.
                                    None if cards.0 == [crate::model::Filter::default()] => true,
                                    None => {
                                        self.unknowable.borrow_mut().get_or_insert_with(|| {
                                            Rejected::Refused {
                                                card: self
                                                    .face_name(*card)
                                                    .unwrap_or("a card")
                                                    .to_string(),
                                                refusal: Unrunnable::new(
                                                    "a card leaving a graveyard the engine can't read",
                                                    "a card left a graveyard whose characteristics the \
                                                     engine doesn't know, and a triggered ability asks \
                                                     what kind of card it is",
                                                ),
                                            }
                                        });
                                        false
                                    }
                                };
                                matched += u32::from(matches);
                            }
                            let times = if *at_once { matched.min(1) } else { matched };
                            (0..times).map(|_| (None, None)).collect()
                        }
                        (TriggerEvent::LosesLife(by), Event::LostLife { player, amount }) => {
                            let lost = match by {
                                lower::CastBy::Anyone => true,
                                lower::CastBy::You => *player == chars.controller,
                                lower::CastBy::Opponents => *player != chars.controller,
                            };
                            lost.then_some((None, Some(*amount))).into_iter().collect()
                        }
                        (TriggerEvent::GainsLife(by), Event::GainedLife { player, amount }) => {
                            let gained = match by {
                                lower::CastBy::Anyone => true,
                                lower::CastBy::You => *player == chars.controller,
                                lower::CastBy::Opponents => *player != chars.controller,
                            };
                            gained
                                .then_some((None, Some(*amount)))
                                .into_iter()
                                .collect()
                        }
                        (TriggerEvent::Looks { by, how }, Event::Looked(q, did)) => {
                            let looked = how == did
                                && match by {
                                    lower::CastBy::Anyone => true,
                                    lower::CastBy::You => *q == chars.controller,
                                    lower::CastBy::Opponents => *q != chars.controller,
                                };
                            looked.then_some((None, None)).into_iter().collect()
                        }
                        (TriggerEvent::Activates { by, kind }, Event::Activated(q, did)) => {
                            let activated = kind == did
                                && match by {
                                    lower::CastBy::Anyone => true,
                                    lower::CastBy::You => *q == chars.controller,
                                    lower::CastBy::Opponents => *q != chars.controller,
                                };
                            activated.then_some((None, None)).into_iter().collect()
                        }
                        (TriggerEvent::Draws { by, nth }, Event::Drew(q)) => {
                            let drew = match by {
                                lower::CastBy::Anyone => true,
                                lower::CastBy::You => *q == chars.controller,
                                lower::CastBy::Opponents => *q != chars.controller,
                            } && nth
                                .is_none_or(|n| self.player(*q).drawn.len() == n as usize);
                            drew.then_some((None, None)).into_iter().collect()
                        }
                        (
                            TriggerEvent::Casts {
                                by,
                                spells,
                                targeting,
                                from_graveyard,
                                nth,
                                spent,
                            },
                            Event::Cast { card, controller },
                        ) => {
                            let printed = self.spell_chars(*card);
                            let caster = match by {
                                lower::CastBy::Anyone => true,
                                lower::CastBy::You => *controller == chars.controller,
                                lower::CastBy::Opponents => *controller != chars.controller,
                            };
                            // CR 601.2c: its targets were chosen before it
                            // became cast (CR 601.2i), so the spell is on
                            // the stack with them.
                            let targets = |f: &crate::model::Filter| match self.stack.iter().find(
                                |s| matches!(s, StackObject::Spell { card: c, .. } if c == card),
                            ) {
                                Some(StackObject::Spell { targets, .. }) => {
                                    targets.iter().any(|t| {
                                        matches!(t, Target::Object(o)
                                        if all.contains_key(o) && f.matches(&seen(*o)))
                                    })
                                }
                                _ => {
                                    self.unknowable.borrow_mut().get_or_insert_with(|| {
                                        Rejected::Refused {
                                            card: self.face_name(*card).unwrap_or("a spell").to_string(),
                                            refusal: Unrunnable::new(
                                                "a spell cast that isn't on the stack",
                                                "a spell was cast that the stack doesn't hold, and a \
                                                 triggered ability asks what it targets",
                                            ),
                                        }
                                    });
                                    false
                                }
                            };
                            // The spell's mana value, X its number (CR
                            // 202.3e), is the event's amount: "that
                            // spell's mana value". It is read as cast, its
                            // mana value on the stack being fixed until it
                            // leaves, and after it the last it had there
                            // (CR 608.2h).
                            let mana_value = printed
                                .as_ref()
                                .filter(|c| spells.matches(c))
                                .map(|c| c.mana_value);
                            // CR 601.2a: where it was put on the stack
                            // from, which only the stack still holds.
                            let from = || match self.stack.iter().find(
                                |s| matches!(s, StackObject::Spell { card: c, .. } if c == card),
                            ) {
                                Some(StackObject::Spell { from_graveyard, .. }) => *from_graveyard,
                                _ => {
                                    self.unknowable.borrow_mut().get_or_insert_with(|| {
                                        Rejected::Refused {
                                            card: self.face_name(*card).unwrap_or("a spell").to_string(),
                                            refusal: Unrunnable::new(
                                                "a spell cast that isn't on the stack",
                                                "a spell was cast that the stack doesn't hold, and a \
                                                 triggered ability asks where it was cast from",
                                            ),
                                        }
                                    });
                                    false
                                }
                            };
                            // `cast_done` recorded this spell last, so the
                            // caster's spells this turn that the filter
                            // matches end with it.
                            let counted = || {
                                nth.is_none_or(|nth| {
                                    let turn = match nth.turns {
                                        lower::CastBy::Anyone => true,
                                        lower::CastBy::You => self.active() == chars.controller,
                                        lower::CastBy::Opponents => {
                                            self.active() != chars.controller
                                        }
                                    };
                                    turn && self
                                        .cast_this_turn
                                        .iter()
                                        .filter(|(q, c)| q == controller && spells.matches(c))
                                        .count()
                                        == nth.n as usize
                                })
                            };
                            // CR 601.2h, 601.2i: its total cost paid
                            // before it became cast, so what was spent on
                            // it is fixed as the ability triggers.
                            let spent_on = || match self.mana_spent.get(card) {
                                Some(n) => Some(n.mana.total()),
                                None => {
                                    self.unknowable.borrow_mut().get_or_insert_with(|| {
                                        Rejected::Refused {
                                            card: self.face_name(*card).unwrap_or("a spell").to_string(),
                                            refusal: Unrunnable::new(
                                                "a spell cast that isn't on the stack",
                                                "a spell was cast that the stack doesn't hold, and a \
                                                 triggered ability asks the mana spent to cast it",
                                            ),
                                        }
                                    });
                                    None
                                }
                            };
                            let fires = caster
                                && mana_value.is_some()
                                && counted()
                                && targeting.as_ref().is_none_or(targets)
                                && (!from_graveyard || from());
                            let amount = if *spent && fires {
                                spent_on()
                            } else {
                                mana_value
                            };
                            (fires && amount.is_some())
                                .then_some((None, amount))
                                .into_iter()
                                .collect()
                        }
                        (TriggerEvent::Blocks(f), Event::Blocked { blockers, .. }) => blockers
                            .iter()
                            .filter(|id| all.contains_key(*id) && f.matches(&seen(**id)))
                            .map(|id| (Some(*id), None))
                            .collect(),
                        (TriggerEvent::AttacksUnblocked(f), Event::Unblocked(ids)) => ids
                            .iter()
                            .filter(|id| all.contains_key(*id) && f.matches(&seen(**id)))
                            .map(|id| (Some(*id), None))
                            .collect(),
                        (TriggerEvent::BecomesBlocked(f), Event::Blocked { blocked, .. }) => {
                            blocked
                                .iter()
                                .filter(|id| all.contains_key(*id) && f.matches(&seen(**id)))
                                .map(|id| (Some(*id), None))
                                .collect()
                        }
                        _ => vec![],
                    }
                };
                // CR 603.2c: an "or" triggers once for the event, by the
                // first of its parts that it is.
                let objects = t
                    .event
                    .parts()
                    .into_iter()
                    .map(fired)
                    .find(|o| !o.is_empty())
                    .unwrap_or_default();
                // A spell cast names its caster, "that player", a draw who
                // drew, and a step beginning the player whose turn it is
                // (CR 102.1).
                let player = match &event {
                    Event::Begins(_) => Some(EventPlayer::Is(self.active)),
                    Event::Cast { controller, .. } => Some(EventPlayer::Is(*controller)),
                    Event::Drew(q) => Some(EventPlayer::Is(*q)),
                    Event::Looked(q, _) => Some(EventPlayer::Is(*q)),
                    Event::Activated(q, _) => Some(EventPlayer::Is(*q)),
                    Event::LostLife { player, .. } => Some(EventPlayer::Is(*player)),
                    Event::GainedLife { player, .. } => Some(EventPlayer::Is(*player)),
                    Event::Discarded { player, .. } => Some(EventPlayer::Is(*player)),
                    Event::DamagedPlayer { player, .. } => Some(EventPlayer::Is(*player)),
                    Event::BecameTarget { controller, .. } => Some(EventPlayer::Is(*controller)),
                    Event::DamagedBy { by, .. } => Some(*by),
                    // Its controller as it last existed (CR 603.10), which
                    // only a trigger on one creature's death reads.
                    Event::Died(id) => Some(EventPlayer::Is(self.last_known[id].chars.controller)),
                    _ => None,
                };
                // CR 603.2: whose turn the event happens in, its source's
                // being saddled (CR 702.171b), or what its controller
                // controls is part of it.
                let in_turn = match &t.during {
                    None => true,
                    Some(lower::During::YourTurn) => self.active() == chars.controller,
                    Some(lower::During::NotYourTurn) => self.active() != chars.controller,
                    Some(lower::During::Saddled) => {
                        self.permanents.get(src).is_some_and(|p| p.saddled)
                    }
                    Some(lower::During::Control(control)) => self.intervening(
                        &lower::Intervening::Control {
                            control: control.clone(),
                            excluding: false,
                            different_names: false,
                        },
                        *src,
                        chars,
                        None,
                        None,
                        None,
                        &all,
                    ),
                };
                // CR 603.4: an intervening "if" checked as it triggers.
                let objects = objects.into_iter().filter(|(triggering, amount)| {
                    in_turn
                        && t.condition.as_ref().is_none_or(|c| {
                            let named = match player {
                                Some(EventPlayer::Is(q)) => Some(q),
                                _ => None,
                            };
                            self.intervening(c, *src, chars, *triggering, named, *amount, &all)
                        })
                });
                for (triggering, amount) in objects {
                    triggered.push(Pending {
                        source: card,
                        object: Some(*src),
                        ability,
                        controller: chars.controller,
                        triggering,
                        amount,
                        player,
                        ordered: false,
                        exiled: None,
                    });
                }
            }
        }
        // CR 603.10a: a creature's own "when this creature dies" looks
        // back at it as it last existed, and so does the dies trigger of
        // each permanent that left beside it in one event (`together`):
        // Goblin Sharpshooter's "Whenever a creature dies" sees each
        // creature Wrath of God destroys with it, whichever left first.
        // One that left earlier in the event, before this one, didn't see
        // it on the battlefield (`trigger_on`'s loop over it), and one
        // still there does.
        // A face-down permanent's characteristics as it last existed name
        // no ability (CR 708.2a), so none of its card's triggers, and a
        // card the log never named, revealed as it left (CR 708.9), has
        // no text to read.
        // CR 603.10a: "when this creature leaves the battlefield" looks
        // back at its source as it last existed, gone to whichever zone.
        if let Event::Left(id) = &event {
            let l = self.last_known[id].clone();
            let runs = self
                .seen(l.card)
                .then(|| &self.printed(l.card, l.printed).runs);
            if let Some(Ok(runs)) = runs {
                for (n, t) in &runs.triggered {
                    if l.chars.abilities.contains(&Ability::Unread(*n))
                        && t.event
                            .parts()
                            .iter()
                            .any(|e| matches!(e, TriggerEvent::LeavesItself))
                    {
                        triggered.push(Pending {
                            source: l.card,
                            object: Some(*id),
                            ability: TriggerOf::Printed(l.printed, *n),
                            controller: l.chars.controller,
                            triggering: None,
                            amount: None,
                            player: None,
                            ordered: false,
                            exiled: None,
                        });
                    }
                }
            }
        }
        // CR 603.10a: a trigger on a sacrifice looks back, so a source
        // sacrificed beside the permanent, or the permanent itself, sees
        // it, as it last existed, as a dies trigger does below.
        if let Event::Sacrificed(id) = &event {
            let gone = self.last_known[id].clone();
            let sources = match &self.together {
                Some(t) => t.clone(),
                None => vec![*id],
            };
            let mut refused = None;
            for x in sources {
                let l = self.last_known[&x].clone();
                let runs = self
                    .seen(l.card)
                    .then(|| &self.printed(l.card, l.printed).runs);
                let Some(Ok(runs)) = runs else { continue };
                for (n, t) in &runs.triggered {
                    if !l.chars.abilities.contains(&Ability::Unread(*n)) {
                        continue;
                    }
                    let Some((by, what)) = t.event.parts().into_iter().find_map(|e| match e {
                        TriggerEvent::Sacrificed { by, what } => Some((by, what)),
                        _ => None,
                    }) else {
                        continue;
                    };
                    let who = sacrificed_by(*by, gone.chars.controller, l.chars.controller);
                    let seen = Seen {
                        id: *id,
                        chars: &gone.chars,
                        source: x,
                        source_chars: &l.chars,
                        source_attached_to: None,
                        source_chosen: None,
                        token: gone.token,
                        counters: &gone.counters,
                        tapped: None,
                        attacking: false,
                        blocking: false,
                        source_defending: self.defending(x),
                    };
                    // What a gone source chose isn't kept, nor what its
                    // intervening "if" would read; what it was attached to
                    // is (`LastKnown.attached_to`), but isn't read here yet.
                    let unkept = |p: &Pred| {
                        matches!(
                            p,
                            Pred::AttachedTo | Pred::OfChosenType | Pred::DefendingControls
                        )
                    };
                    let rest = Filter(what.0.iter().filter(|p| !unkept(p)).cloned().collect());
                    if who
                        && rest.matches(&seen)
                        && (what.0.iter().any(unkept) || t.condition.is_some())
                    {
                        refused.get_or_insert(Rejected::Refused {
                            card: self.face_name(l.card).unwrap_or("a permanent").to_string(),
                            refusal: Unrunnable::new(
                                "a sacrifice trigger relative to a source that left beside it",
                                "a sacrifice trigger reads what its source was attached to or \
                                 chose, or has an intervening \"if\", and the source left the \
                                 battlefield in the same event, as it last existed without \
                                 either",
                            ),
                        });
                        continue;
                    }
                    if who && what.matches(&seen) {
                        triggered.push(Pending {
                            source: l.card,
                            object: Some(x),
                            ability: TriggerOf::Printed(l.printed, *n),
                            controller: l.chars.controller,
                            triggering: None,
                            amount: None,
                            player: None,
                            ordered: false,
                            exiled: None,
                        });
                    }
                }
            }
            if let Some(r) = refused {
                self.halted.get_or_insert(r);
            }
        }
        if let Event::Died(id) = &event {
            let died = self.last_known[id].clone();
            let sources = match &self.together {
                Some(t) => t.clone(),
                None => vec![*id],
            };
            let mut refused = None;
            for x in sources {
                let l = self.last_known[&x].clone();
                let runs = self
                    .seen(l.card)
                    .then(|| &self.printed(l.card, l.printed).runs);
                let Some(Ok(runs)) = runs else { continue };
                'ability: for (n, t) in &runs.triggered {
                    if !l.chars.abilities.contains(&Ability::Unread(*n)) {
                        continue;
                    }
                    // CR 603.2c: an "or" triggers once for the event, by
                    // the first of its parts that it is: Headless Rider's
                    // own death, or another Zombie's beside it.
                    let parts = t.event.parts().into_iter().filter_map(|e| match e {
                        TriggerEvent::Dies(f) => Some((f, false)),
                        TriggerEvent::DiesAtOnce(f) => Some((f, true)),
                        _ => None,
                    });
                    for (f, at_once) in parts {
                        let seen = Seen {
                            id: *id,
                            chars: &died.chars,
                            source: x,
                            source_chars: &l.chars,
                            source_attached_to: None,
                            source_chosen: None,
                            token: died.token,
                            counters: &died.counters,
                            tapped: None,
                            attacking: false,
                            blocking: false,
                            source_defending: self.defending(x),
                        };
                        // What a source gone beside the creature was attached
                        // to or chose isn't kept as it last existed, nor what
                        // an intervening "if" would read of the battlefield
                        // before the event, so a trigger the rest of whose
                        // filter matches and that reads either is refused.
                        let unkept = |p: &Pred| {
                            matches!(
                                p,
                                Pred::AttachedTo | Pred::OfChosenType | Pred::DefendingControls
                            )
                        };
                        let rest = Filter(f.0.iter().filter(|p| !unkept(p)).cloned().collect());
                        if x != *id
                            && rest.matches(&seen)
                            && (f.0.iter().any(unkept) || t.condition.is_some())
                        {
                            refused.get_or_insert(Rejected::Refused {
                                card: self.face_name(l.card).unwrap_or("a permanent").to_string(),
                                refusal: Unrunnable::new(
                                    "a dies trigger relative to a source that left beside it",
                                    "a dies trigger reads what its source was attached to or \
                                     chose, or has an intervening \"if\", and the source left the \
                                     battlefield in the same event, as it last existed without \
                                     either",
                                ),
                            });
                            continue 'ability;
                        }
                        if !f.matches(&seen) {
                            continue;
                        }
                        // CR 603.2c: "one or more" fires once for the event,
                        // on the first of it the filter matches.
                        let once = !at_once
                            || self
                                .died_together
                                .iter()
                                .find(|y| {
                                    let d = &self.last_known[*y];
                                    f.matches(&Seen {
                                        id: **y,
                                        chars: &d.chars,
                                        token: d.token,
                                        counters: &d.counters,
                                        ..seen
                                    })
                                })
                                .is_none_or(|y| y == id);
                        // As the battlefield's sources do, a part that
                        // fired already for this event gives way to the
                        // next.
                        if !once {
                            continue;
                        }
                        // CR 603.4: its intervening "if" read as it triggers,
                        // from the source as it last existed.
                        if t.condition.as_ref().is_none_or(|c| {
                            self.intervening(c, x, &l.chars, None, None, None, &all)
                        }) {
                            triggered.push(Pending {
                                source: l.card,
                                object: Some(x),
                                ability: TriggerOf::Printed(l.printed, *n),
                                controller: l.chars.controller,
                                // As the battlefield's sources record it.
                                triggering: (!at_once).then_some(*id),
                                amount: None,
                                // As the battlefield's sources see it, of a
                                // source that left first (CR 603.10a).
                                player: Some(EventPlayer::Is(died.chars.controller)),
                                ordered: false,
                                exiled: None,
                            });
                        }
                        continue 'ability;
                    }
                }
            }
            if let Some(r) = refused {
                self.halted.get_or_insert(r);
            }
        }
        // CR 113.6k: "when you cast this spell" triggers from the stack,
        // its controller the caster; a face-down spell has no abilities
        // (CR 708.2).
        let face_down = |c: CardId| {
            self.stack.iter().any(
                |o| matches!(o, StackObject::Spell { card, via: Via::FaceDown, .. } if *card == c),
            )
        };
        if let Some((card, controller)) = match &event {
            Event::Cast { card, controller } if !face_down(*card) => Some((card, controller)),
            _ => None,
        } {
            let printed = self.printed_up(*card);
            if let Ok(runs) = &self.printed(*card, printed).runs {
                for (n, t) in &runs.triggered {
                    if t.event.parts().contains(&&TriggerEvent::CastsItself) {
                        // CR 702.40a: storm counts the spells cast before
                        // this one this turn, by anyone: `cast_done` has
                        // recorded this one last. One it couldn't record
                        // has already refused the step (`unknowable`), and
                        // the count is `None`, refused, only if nothing
                        // was recorded at all.
                        let storm = matches!(t.program.effects.as_slice(), [Effect::Storm]);
                        let before = self.cast_this_turn.len().checked_sub(1);
                        triggered.push(Pending {
                            source: *card,
                            object: None,
                            ability: TriggerOf::Printed(printed, *n),
                            controller: *controller,
                            triggering: None,
                            amount: if storm {
                                before.map(|k| k as u32)
                            } else {
                                None
                            },
                            player: Some(EventPlayer::Is(*controller)),
                            ordered: false,
                            exiled: None,
                        });
                    }
                }
            }
        }
        // CR 702.62a: each suspended card of the active player's, at the
        // beginning of their upkeep.
        if let Event::Begins(TurnStep::Upkeep) = &event {
            for (c, _) in self.suspended.iter() {
                let owner = self.owner(*c);
                if owner == self.active {
                    triggered.push(Pending {
                        source: *c,
                        object: None,
                        ability: TriggerOf::Suspend(false),
                        controller: owner,
                        triggering: None,
                        amount: None,
                        player: None,
                        ordered: false,
                        exiled: None,
                    });
                }
            }
        }
        // CR 113.6m, 108.4a, 603.3a: a card's ability that moves it out of
        // its owner's graveyard triggers there, its controller its owner,
        // as does one whose intervening "if" says its card is in its
        // owner's graveyard (CR 113.6b, 603.4), which holds as it is
        // looked for there. Only a step beginning triggers one yet.
        if let Event::Begins(step) = &event {
            for (q, player) in self.players.iter().enumerate() {
                let owner = PlayerId(q as u8);
                for c in player.graveyard.iter() {
                    let Some(runs) = self.known(*c).and_then(|k| k.runs.as_ref().ok()) else {
                        continue;
                    };
                    for (n, t) in &runs.triggered {
                        let TriggerEvent::Begins { step: s, whose } = &t.event else {
                            continue;
                        };
                        let mine = owner == self.active;
                        let holds = match whose {
                            lower::Whose::Yours => mine,
                            lower::Whose::Each => true,
                            lower::Whose::Opponents => !mine,
                        };
                        if t.from_graveyard()
                            && s == step
                            && holds
                            && matches!(t.condition, None | Some(lower::Intervening::InGraveyard))
                            && t.during.is_none()
                        {
                            triggered.push(Pending {
                                source: *c,
                                object: None,
                                ability: TriggerOf::Printed(self.printed_up(*c), *n),
                                controller: owner,
                                triggering: None,
                                amount: None,
                                player: Some(EventPlayer::Is(self.active)),
                                ordered: false,
                                exiled: None,
                            });
                        }
                    }
                }
            }
        }
        // CR 113.6b, 108.4a, 603.4: an ability whose intervening "if"
        // says its card is exiled triggers there, its controller the
        // card's owner, once for each attacking creature it names. Its
        // filter reads nothing of a source on the battlefield
        // (`lower::triggered`).
        if let Event::Unblocked(ids) = &event {
            let nowhere = ObjectId(u32::MAX);
            // A card in exile the game can't read could be one whose
            // ability works there. A hidden one is passed over when the
            // caller presumes hidden cards inert (`presume_graveyard_inert`):
            // a trigger of its would be a line of its own, which a replay
            // then can't follow and stops at by name.
            // A card exiled face down has no abilities there (CR 406.3a).
            let face_up = |c: &&CardId| !self.exiled_face_down.contains(*c);
            let unread = self
                .exile
                .iter()
                .filter(face_up)
                .find_map(|c| match self.known(*c) {
                    None if self.presume_inert => None,
                    None => Some(("a hidden card".to_string(), None)),
                    Some(k) => match &k.runs {
                        Err(why) if k.in_exile => Some((k.text.name.clone(), Some(why.clone()))),
                        _ => None,
                    },
                });
            if let Some((card, why)) = unread {
                self.halted = Some(Rejected::Refused {
                    card,
                    refusal: why.unwrap_or_else(|| {
                        Unrunnable::new(
                            "a hidden card in exile",
                            "a card no one has named is in exile as a creature attacks \
                             unblocked, where an ability of it could trigger",
                        )
                    }),
                });
                return;
            }
            for c in self.exile.iter().filter(face_up) {
                let Some(runs) = self.known(*c).and_then(|k| k.runs.as_ref().ok()) else {
                    continue;
                };
                let owner = self.owner(*c);
                let stamp = self.exile_stamps[c];
                let mut source_chars = runs.lowered.chars.clone();
                source_chars.controller = owner;
                for (n, t) in &runs.triggered {
                    let TriggerEvent::AttacksUnblocked(f) = &t.event else {
                        continue;
                    };
                    if !t.from_exile() {
                        continue;
                    }
                    for id in ids {
                        let Some(chars) = all.get(id) else { continue };
                        let seen = Seen {
                            id: *id,
                            chars,
                            source: nowhere,
                            source_chars: &source_chars,
                            source_attached_to: None,
                            source_chosen: None,
                            token: self.battlefield.objects[id].token,
                            counters: &self.battlefield.objects[id].counters,
                            tapped: self.permanents.get(id).map(|p| p.tapped),
                            attacking: self.battlefield.attacking.contains(id),
                            blocking: self.battlefield.blocking.contains(id),
                            source_defending: None,
                        };
                        if f.matches(&seen) {
                            triggered.push(Pending {
                                source: *c,
                                object: None,
                                ability: TriggerOf::Printed(self.printed_up(*c), *n),
                                controller: owner,
                                triggering: Some(*id),
                                amount: None,
                                player: None,
                                ordered: false,
                                exiled: Some(stamp),
                            });
                        }
                    }
                }
            }
        }
        // CR 603.7b–c: a delayed trigger waiting for this step, of a
        // later turn than the one it was created in, triggers once; one
        // waiting for the next such step, at the first to begin since it
        // was created (CR 513.2).
        if let Event::Begins(step) = &event {
            for (k, d) in self.delayed.iter_mut().enumerate() {
                let Waits::Step {
                    step: waits,
                    created,
                    next,
                } = d.waits
                else {
                    continue;
                };
                if !d.fired && waits == *step && (next || created < self.turn) {
                    d.fired = true;
                    triggered.push(Pending {
                        source: d.source,
                        object: d.object,
                        ability: TriggerOf::Delayed(k as u32),
                        controller: d.controller,
                        triggering: None,
                        amount: None,
                        player: None,
                        ordered: false,
                        exiled: None,
                    });
                }
            }
        }
        // CR 701.66a, 603.10a: earthbend's delayed trigger, on its land
        // put into its owner's graveyard (it died, CR 700.4) or into
        // exile, wherever a replacement didn't send it instead.
        if let Event::Left(id) = &event {
            let card = self.last_known[id].card;
            let went = match self.died_as.get(id) {
                Some(stamp) => Some(Went {
                    card,
                    to: WentTo::Graveyard,
                    stamp: *stamp,
                }),
                None if self.exile.contains(&card) => Some(Went {
                    card,
                    to: WentTo::Exile,
                    // Every card is stamped as it goes there (`put_in_exile`).
                    stamp: self.exile_stamps[&card],
                }),
                None => None,
            };
            if let Some(w) = went {
                for (k, d) in self.delayed.iter_mut().enumerate() {
                    let Waits::DiesOrExiled { object, went } = &mut d.waits else {
                        continue;
                    };
                    if !d.fired && *object == *id {
                        d.fired = true;
                        *went = Some(w);
                        triggered.push(Pending {
                            source: d.source,
                            object: d.object,
                            ability: TriggerOf::Delayed(k as u32),
                            controller: d.controller,
                            triggering: Some(*id),
                            amount: None,
                            player: None,
                            ordered: false,
                            exiled: None,
                        });
                    }
                }
            }
        }
        // CR 700.4, 603.10a: "when that creature dies this turn", of the
        // permanent put into a graveyard from the battlefield, which is
        // what dying is, whatever it was by then.
        if let Event::Left(id) = &event {
            if self.died_as.contains_key(id) {
                let turn = self.turn;
                for (k, d) in self.delayed.iter_mut().enumerate() {
                    let Waits::DiesThisTurn { object, created } = d.waits else {
                        continue;
                    };
                    if !d.fired && object == *id && created == turn {
                        d.fired = true;
                        triggered.push(Pending {
                            source: d.source,
                            object: d.object,
                            ability: TriggerOf::Delayed(k as u32),
                            controller: d.controller,
                            triggering: Some(*id),
                            amount: None,
                            player: None,
                            ordered: false,
                            exiled: None,
                        });
                    }
                }
            }
        }
        for t in triggered {
            if self.keeps_once_each_turn(&t) {
                self.pending.push_back(t);
            }
        }
    }

    /// "This ability triggers only once each turn": whether `t`, as it
    /// triggers, is kept. Each object's limited ability triggers at most
    /// once each turn; a later triggering that turn is no triggering and
    /// is dropped. Called once for each trigger as it becomes pending,
    /// never again as it waits there. One with no object to key it by is
    /// refused by name (the game halts) and dropped.
    pub(super) fn keeps_once_each_turn(&mut self, t: &Pending) -> bool {
        let TriggerOf::Printed(side, n) = t.ability else {
            return true;
        };
        if !self.face_runs(t.source, side).once_each_turn.contains(&n) {
            return true;
        }
        let Some(o) = t.object else {
            self.halted.get_or_insert(Rejected::Refused {
                card: self.face_name(t.source).unwrap_or("a card").to_string(),
                refusal: Unrunnable::new(
                    "a trigger limited to once each turn from no permanent",
                    "limits a triggered ability of a card not on the battlefield to once each \
                     turn, which the game doesn't key",
                ),
            });
            return false;
        };
        self.triggered_once.insert((o, t.ability)).is_none()
    }

    /// Whether some player other than `p` lost life this turn (CR 119.3).
    pub(super) fn opponent_lost_life(&self, p: PlayerId) -> bool {
        self.players
            .iter()
            .enumerate()
            .any(|(q, pl)| q != p.0 as usize && pl.lost_life)
    }

    /// Whether what happened this turn holds, asked by an ability `you`
    /// control: of the permanents as they last existed on the battlefield
    /// (CR 608.2h), and "under your control" of their controller then.
    pub(super) fn happened_this_turn(
        &self,
        t: &lower::ThisTurn,
        you: PlayerId,
        source: Option<ObjectId>,
    ) -> bool {
        let of = |yours: bool, c: &Chars| !yours || c.controller == you;
        match t {
            lower::ThisTurn::PermanentLeft {
                left,
                yours,
                or_warped,
            } => {
                (*or_warped && self.warped_this_turn)
                    || self
                        .left_this_turn
                        .iter()
                        .any(|c| of(*yours, c) && left.matches_card(c))
            }
            lower::ThisTurn::Died {
                died,
                yours,
                at_least,
            } => {
                self.died_this_turn
                    .iter()
                    .filter(|c| of(*yours, c) && died.matches_card(c))
                    .count() as u32
                    >= *at_least
            }
            lower::ThisTurn::Entered {
                entered,
                yours,
                another,
            } => self.arrived_this_turn.iter().any(|(id, c)| {
                of(*yours, c) && !(*another && Some(*id) == source) && entered.matches_card(c)
            }),
            lower::ThisTurn::YouCast { spells, at_least } => {
                self.cast_this_turn
                    .iter()
                    .filter(|(q, c)| *q == you && spells.matches(c))
                    .count() as u32
                    >= *at_least
            }
            lower::ThisTurn::GainedLife => self.player(you).gained_life > 0,
            lower::ThisTurn::CardLeftYourGraveyard => self.player(you).card_left_graveyard,
            lower::ThisTurn::YouDrew { at_least } => {
                self.player(you).drawn.len() as u32 >= *at_least
            }
            lower::ThisTurn::OpponentLostLife => self.opponent_lost_life(you),
            // CR 508.1: only the active player declares attackers, and
            // the record of them is this turn's.
            lower::ThisTurn::YouAttacked => {
                self.active() == you && !self.attacked_this_turn.is_empty()
            }
            lower::ThisTurn::YouPutCounters { counter, on } => {
                let on_it = |id: ObjectId, c: &Chars| match on {
                    lower::CountersOn::Itself => match source {
                        Some(s) => id == s,
                        None => {
                            self.unknowable
                                .borrow_mut()
                                .get_or_insert_with(|| Rejected::Refused {
                                    card: "a spell".to_string(),
                                    refusal: Unrunnable::new(
                                        "counters put on itself this turn, asked of no object",
                                        "asks whether counters were put on its own object, \
                                         and the asking has none",
                                    ),
                                });
                            // zero: the game is refused, so this answer is never acted on.
                            false
                        }
                    },
                    lower::CountersOn::Matching(f) => f.matches_card(c),
                };
                self.counters_this_turn.iter().any(|(by, id, c, kinds)| {
                    *by == you
                        && counter.as_ref().is_none_or(|k| kinds.contains(k))
                        && on_it(*id, c)
                })
            }
        }
    }

    /// The spell a permanent was, as it is or last existed (CR 608.2h):
    /// `Some(None)` if it was no spell. `None`, refused by name, for an
    /// object the game no longer knows (a player who left took it, CR
    /// 800.4a) or none at all.
    fn spell_was(&self, id: Option<ObjectId>) -> Option<Option<SpellWas>> {
        let known = id.and_then(|id| match self.permanents.get(&id) {
            Some(p) => Some(self.spell_mana.get(&p.card).copied()),
            None => self.last_known.get(&id).map(|l| l.spell_mana),
        });
        if known.is_none() {
            self.unknowable
                .borrow_mut()
                .get_or_insert_with(|| Rejected::Refused {
                    card: "a permanent".to_string(),
                    refusal: Unrunnable::new(
                        "how a permanent gone unseen was cast",
                        "an intervening if asks how a permanent was cast, and the game no \
                         longer knows it",
                    ),
                });
        }
        known
    }

    /// "If you cast it": of its source or of the object its event names,
    /// as it is or last existed (CR 608.2h), it was a spell `you` cast
    /// (CR 601.2a).
    pub(super) fn you_cast(
        &self,
        of: lower::CastOf,
        source: ObjectId,
        triggering: Option<ObjectId>,
        you: PlayerId,
    ) -> bool {
        let id = match of {
            lower::CastOf::Itself => Some(source),
            lower::CastOf::Triggering => triggering,
        };
        match self.spell_was(id) {
            Some(Some(was)) => was.caster == you,
            // No spell, so no one cast it.
            Some(None) => false,
            // Refused by `spell_was`; the game stops there.
            None => false,
        }
    }

    /// Whether an intervening "if" holds (CR 603.4): the permanents the
    /// source's controller controls that it counts, read from the source,
    /// less the object the event names when it says "other"; or the source
    /// having come under its controller's control since their last upkeep
    /// began, which is their previous turn's (CR 702.30a).
    // The object, player and amount are each what the event named, read
    // apart at each caller: Pending's, Resuming's, a leaving's.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn intervening(
        &self,
        c: &lower::Intervening,
        source: ObjectId,
        source_chars: &Chars,
        triggering: Option<ObjectId>,
        player: Option<PlayerId>,
        amount: Option<u32>,
        all: &BTreeMap<ObjectId, Chars>,
    ) -> bool {
        let (control, excluding, different_names) = match c {
            lower::Intervening::Control {
                control,
                excluding,
                different_names,
            } => (control, *excluding, *different_names),
            lower::Intervening::OnBattlefield => {
                return self.battlefield.objects.contains_key(&source)
            }
            lower::Intervening::Tapped => {
                return self.permanents.get(&source).is_some_and(|p| p.tapped)
            }
            // CR 608.2h: of the source as it is now, or as it last
            // existed if it has left.
            lower::Intervening::IsType(t) => return source_chars.types.contains(t),
            lower::Intervening::Exiled | lower::Intervening::InGraveyard => {
                unreachable!(
                    "an ability that functions in exile or a graveyard is read of its card there"
                )
            }
            lower::Intervening::Evoked => {
                return self
                    .permanents
                    .get(&source)
                    .is_some_and(|p| self.evoked.contains(&p.card))
            }
            // CR 608.2h: as it last existed, if it has left as its
            // trigger resolves.
            lower::Intervening::Kicked => {
                return match self.permanents.get(&source) {
                    Some(p) => self.kicked.contains(&p.card),
                    None => self.last_known.get(&source).is_some_and(|l| l.kicked),
                }
            }
            // Lowered only of its own entering, so the source is a
            // permanent or has left with a last known state; as it last
            // existed then (CR 608.2h). Each type at least as much as
            // the condition names (CR 601.2h).
            lower::Intervening::SpentToCast(needs) => {
                return match self.spell_was(Some(source)) {
                    Some(Some(was)) => was.mana.contains(needs),
                    // CR 601.2h: no spell, so no mana was spent to cast it.
                    Some(None) => false,
                    // Refused by `spell_was`; the game stops there.
                    None => false,
                };
            }
            // Of its own entering, or of the creature whose entering
            // triggered it (The Sibsig Ceremony's "if you cast it"), as
            // it is or last existed (CR 608.2h): it was a spell its
            // ability's controller cast (CR 601.2, 109.5).
            // As it triggers, the source's controller is the ability's
            // (CR 109.5); `resolve` asks it of the ability's own.
            lower::Intervening::YouCast(of) => {
                return self.you_cast(*of, source, triggering, source_chars.controller)
            }
            // Only a "dies" trigger of its own has it (`lower::keyword_trigger`),
            // so the source has left and has a last known state.
            lower::Intervening::HadNo(counter) => {
                let Some(l) = self.last_known.get(&source) else {
                    unreachable!("HadNo is only a dies trigger's, of a source that left");
                };
                return l.counters.get(counter).is_none_or(|n| *n == 0);
            }
            lower::Intervening::LifeGained(cmp, n) => {
                return cmp.holds(self.player(source_chars.controller).gained_life, *n)
            }
            lower::Intervening::Not(c) => {
                return !self.intervening(c, source, source_chars, triggering, player, amount, all)
            }
            lower::Intervening::OpponentLostLife => {
                return self.opponent_lost_life(source_chars.controller)
            }
            lower::Intervening::ThisTurn(t) => {
                return self.happened_this_turn(t, source_chars.controller, Some(source))
            }
            // Lowered only of a spell cast, which names its caster.
            lower::Intervening::TheirTurn => {
                let Some(q) = player else {
                    unreachable!("a spell cast names its caster")
                };
                return q == self.active();
            }
            lower::Intervening::CardsInYourGraveyard { count, filter } => {
                let card = self
                    .permanents
                    .get(&source)
                    .map(|p| p.card)
                    .or_else(|| self.last_known.get(&source).map(|l| l.card))
                    .and_then(|c| self.face_name(c))
                    .unwrap_or("a triggered ability")
                    .to_string();
                return self.graveyard_holds(source_chars.controller, filter, *count, &card);
            }
            // Lowered only of a step's beginning, which names its player.
            lower::Intervening::HandOf(count) => {
                let Some(q) = player else {
                    unreachable!("a step's beginning names the player whose turn it is")
                };
                return count.holds(self.player(q).hand.len() as u32);
            }
            // Lowered only of a spell cast whose mana spent the trigger
            // records as its amount.
            lower::Intervening::ManaSpent(count) => {
                let Some(n) = amount else {
                    unreachable!("a cast trigger reading the mana spent records it")
                };
                return count.holds(n);
            }
            // Lowered only of increment's cast trigger, whose mana spent
            // the trigger records as its amount. Of the source as it is,
            // or as it last existed (CR 608.2h); a creature's
            // characteristics always carry a power and toughness.
            lower::Intervening::Increment => {
                let Some(n) = amount else {
                    unreachable!("increment's cast trigger records the mana spent")
                };
                return source_chars.is(CardType::Creature)
                    && source_chars
                        .pt
                        .is_some_and(|pt| n as i32 > pt.power || n as i32 > pt.toughness);
            }
            lower::Intervening::ArrivedSinceLastUpkeep => {
                let last = self.player(source_chars.controller).last_turn;
                return self
                    .permanents
                    .get(&source)
                    .is_some_and(|p| last.is_none_or(|t| p.since >= t));
            }
        };
        let counted = all.iter().filter(|(o, ch)| {
            ch.controller == source_chars.controller
                && !(excluding && Some(**o) == triggering)
                && control.any_of.iter().any(|f| {
                    f.matches(&Seen {
                        id: **o,
                        chars: ch,
                        source,
                        source_chars,
                        source_attached_to: self
                            .battlefield
                            .objects
                            .get(&source)
                            .and_then(|x| x.attached_to),
                        source_chosen: self
                            .battlefield
                            .objects
                            .get(&source)
                            .and_then(|x| x.chosen_type.as_ref()),
                        token: self.battlefield.objects[*o].token,
                        counters: &self.battlefield.objects[*o].counters,
                        tapped: self.permanents.get(*o).map(|p| p.tapped),
                        attacking: self.battlefield.attacking.contains(*o),
                        blocking: self.battlefield.blocking.contains(*o),
                        source_defending: self.defending(source),
                    })
                })
        });
        if !different_names {
            return control.count.holds(counted.count() as u32);
        }
        // CR 201.2b: each with a name and none shared, so the count is of
        // the names. A face-down permanent has none (CR 708.2a); one whose
        // card no one has seen has a name no one knows.
        let mut names = BTreeSet::new();
        for (o, _) in counted {
            let perm = &self.permanents[o];
            if perm.face_down {
                continue;
            }
            // CR 201.2a: a card of two names, which a set of names can't
            // count, reads as one name joined.
            let name = self.face_name(perm.card).filter(|n| !n.contains(" // "));
            let Some(name) = name else {
                self.unknowable
                    .borrow_mut()
                    .get_or_insert_with(|| Rejected::Refused {
                        card: self
                            .permanents
                            .get(&source)
                            .and_then(|p| self.face_name(p.card))
                            .unwrap_or("a permanent")
                            .to_string(),
                        refusal: Unrunnable::new(
                            "DifferentNames of a hidden permanent or one of two names",
                            "counts the names of permanents, and one of them is a card no \
                             one has seen or has two names",
                        ),
                    });
                return false;
            };
            names.insert(name);
        }
        control.count.holds(names.len() as u32)
    }
}

/// Whether the player a sacrifice trigger names sacrificed it: the
/// sacrificed permanent's controller, as it last existed (CR 701.21a),
/// against the trigger's source's.
fn sacrificed_by(by: lower::CastBy, sacrificer: PlayerId, source: PlayerId) -> bool {
    match by {
        lower::CastBy::Anyone => true,
        lower::CastBy::You => sacrificer == source,
        lower::CastBy::Opponents => sacrificer != source,
    }
}
