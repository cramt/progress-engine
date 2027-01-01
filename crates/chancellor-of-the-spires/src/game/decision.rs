//! What the game asks next: the `Decision` a stopped game returns, with
//! the legal answers it offers.

use super::*;

impl Game {
    /// What the game is waiting on, with the legal answers.
    pub fn decision(&self) -> Decision {
        match &self.waiting {
            Waiting::Over(o) => Decision::Over(*o),
            Waiting::Mulligan { player, .. } => Decision::Mulligan {
                player: *player,
                powder: self.powders(*player),
            },
            Waiting::OpeningHand { player } => {
                let hand = &self.player(*player).hand;
                Decision::OpeningHand {
                    player: *player,
                    cards: hand
                        .iter()
                        .copied()
                        .filter(|c| self.opening(*c).is_some())
                        .collect(),
                }
            }
            Waiting::Bottom { player, count, .. } => Decision::Bottom {
                player: *player,
                count: *count,
                hand: self.player(*player).hand.iter().copied().collect(),
            },
            Waiting::Discard {
                player,
                count,
                random,
                ..
            } => Decision::Discard {
                player: *player,
                count: *count,
                random: *random,
                hand: self.player(*player).hand.iter().copied().collect(),
            },
            Waiting::Targets {
                player,
                card,
                slots,
                choosing,
            } => {
                let (controller, object) = match choosing {
                    Choosing::Spell { .. } => (*player, None),
                    Choosing::Ability { object, .. } => (*player, Some(*object)),
                    Choosing::Trigger { pending, .. } => (pending.controller, pending.object),
                };
                let source = self.source_chars(*card, object);
                Decision::Targets {
                    player: *player,
                    card: *card,
                    word: slots
                        .iter()
                        .enumerate()
                        .map(|(k, s)| s.word().unwrap_or(k))
                        .collect(),
                    theirs: slots.iter().map(TargetSpec::theirs).collect(),
                    slots: slots
                        .iter()
                        .map(|s| {
                            self.legal_targets(
                                s,
                                controller,
                                source.as_ref(),
                                object,
                                self.choosing_x(choosing),
                            )
                        })
                        .collect(),
                }
            }
            Waiting::Order {
                player, pending, ..
            } => Decision::Order {
                player: *player,
                triggers: pending.iter().map(|p| p.source).collect(),
            },
            Waiting::ChooseFromHand {
                chooser,
                whose,
                filter,
                may,
                then,
                ..
            } => {
                let hand: Vec<CardId> = self.player(*whose).hand.iter().copied().collect();
                let read = |c: &CardId| self.known(*c).and_then(|k| k.printed.as_ref());
                Decision::ChooseFromHand {
                    player: *chooser,
                    whose: *whose,
                    then: *then,
                    legal: hand
                        .iter()
                        .copied()
                        .filter(|c| read(c).is_some_and(|ch| filter.matches(ch)))
                        .collect(),
                    unsure: hand.iter().filter(|c| read(c).is_none()).count(),
                    may: *may,
                    hand,
                }
            }
            Waiting::UntapUpTo {
                player,
                n,
                on,
                resume,
            } => Decision::UntapUpTo {
                player: *player,
                n: *n,
                legal: self.untappable(resume, on),
            },
            Waiting::PayOptional { player, card, .. } => Decision::PayOptional {
                player: *player,
                card: *card,
                cost: self
                    .runs_of(*card)
                    .optional
                    .clone()
                    .expect("only a spell with an optional cost is asked so"),
            },
            Waiting::BlightCost { player, spell, n } => Decision::Blight {
                player: *player,
                card: *spell,
                n: *n,
                legal: self.blightable(*player),
            },
            Waiting::Blight {
                player, spell, n, ..
            } => Decision::Blight {
                player: *player,
                card: *spell,
                n: *n,
                legal: self.blightable(*player),
            },
            Waiting::TopOrBottom {
                player,
                spell,
                object,
                ..
            } => Decision::TopOrBottom {
                player: *player,
                card: *spell,
                object: *object,
            },
            Waiting::CastFromHand {
                player,
                max,
                resume,
            } => {
                // CR 101.2: a player who can't cast spells now is offered
                // none of their hand, and the instruction casts nothing.
                let barred = self.cant_cast_now(*player);
                let hand: Vec<CardId> = self.player(*player).hand.iter().copied().collect();
                // CR 709.3a: a split card as the half cast, its front.
                let known = |c: &CardId| self.known(*c).map(|k| self.evaluated(*c, k));
                let read = |c: &CardId| known(c).and_then(|k| k.printed.as_ref());
                // CR 305.9, 202.3: a spell, so not a land, whose mana
                // value is at most the instruction's.
                let filter = CardFilter(vec![Filter(vec![
                    Pred::IsNot(Prop::Type(CardType::Land)),
                    Pred::ManaValue(Cmp::AtMost, *max),
                ])]);
                // CR 601.2c, 601.2h: one that can begin to be cast, with
                // a legal target for each it needs and what its
                // additional cost moves; a card the engine can't run is
                // offered, and refused by name as it is cast.
                let castable = |c: &CardId| match known(c).map(|k| (k, &k.runs)) {
                    Some((k, Ok(runs))) => {
                        self.spell_targetable(runs, *player, k.printed.as_ref())
                            && runs.additional.as_ref().is_none_or(|more| {
                                self.additional_payable(*player, *c, &Default::default(), more)
                            })
                    }
                    Some((_, Err(_))) => true,
                    None => false,
                };
                Decision::CastFromHand {
                    player: *player,
                    source: resume.what.card(),
                    legal: hand
                        .iter()
                        .copied()
                        .filter(|c| {
                            !barred && read(c).is_some_and(|ch| filter.matches(ch)) && castable(c)
                        })
                        .collect(),
                    unsure: hand.iter().filter(|c| !barred && read(c).is_none()).count(),
                    max: *max,
                    hand,
                }
            }
            Waiting::EachDiscards {
                choosers, random, ..
            } => Decision::Discard {
                player: choosers[0].0,
                count: choosers[0].1,
                random: *random,
                hand: self.player(choosers[0].0).hand.iter().copied().collect(),
            },
            Waiting::ExileFromHand { choosers, .. } => Decision::ExileFromHand {
                player: choosers[0],
                hand: self.player(choosers[0]).hand.iter().copied().collect(),
            },
            Waiting::Scry { player, cards, .. } => Decision::Scry {
                player: *player,
                cards: cards.clone(),
            },
            Waiting::Surveil { player, cards, .. } => Decision::Surveil {
                player: *player,
                cards: cards.clone(),
            },
            Waiting::Reveal {
                player,
                cards,
                blind,
                ..
            } => Decision::Reveal {
                player: *player,
                cards: cards.clone(),
                blind: *blind,
            },
            Waiting::RevealUntil { player, cards, .. } => Decision::RevealUntil {
                player: *player,
                cards: cards.clone(),
            },
            Waiting::SeparatePiles { player, cards, .. } => Decision::SeparatePiles {
                player: *player,
                cards: cards.clone(),
            },
            Waiting::ChoosePile { player, piles, .. } => Decision::ChoosePile {
                player: *player,
                piles: piles.clone(),
            },
            Waiting::ChooseMatching {
                player,
                cards,
                up_to,
                filter,
                total_mana_value,
                reveals,
                enters,
                ..
            } => Decision::ChooseMatching {
                player: *player,
                cards: cards.clone(),
                up_to: *up_to,
                filter: filter.clone(),
                total_mana_value: *total_mana_value,
                reveals: *reveals,
                enters: *enters,
            },
            Waiting::ExileOnePerType { player, cards, .. } => Decision::ExileOnePerType {
                player: *player,
                cards: cards.clone(),
            },
            Waiting::ChooseAmong {
                player, cards, n, ..
            } => Decision::ChooseAmong {
                player: *player,
                cards: cards.clone(),
                n: *n,
            },
            Waiting::Arrange {
                player, cards, top, ..
            } => Decision::Arrange {
                player: *player,
                cards: cards.clone(),
                top: *top,
            },
            Waiting::May { player, at } => Decision::May {
                player: *player,
                card: at.what.card(),
            },
            Waiting::PutFromHand { player, filter, .. } => {
                let hand: Vec<CardId> = self.player(*player).hand.iter().copied().collect();
                Decision::PutFromHand {
                    player: *player,
                    legal: hand
                        .iter()
                        .copied()
                        .filter(|c| self.finds(*c, filter))
                        .collect(),
                    unsure: hand
                        .iter()
                        .filter(|c| match self.known(**c) {
                            None => true,
                            Some(k) => k.found_by(filter, true).is_err(),
                        })
                        .count(),
                    hand,
                }
            }
            Waiting::Attackers { player } => {
                let can = self.can_attack(*player);
                let defenders: Vec<PlayerId> = (0..self.players.len())
                    .map(|q| PlayerId(q as u8))
                    .filter(|q| q != player && !self.player(*q).left)
                    .collect();
                let must = self.must_attack_now(&can, &defenders);
                Decision::Attackers {
                    player: *player,
                    can,
                    defenders,
                    must,
                }
            }
            Waiting::Blockers { player, .. } => Decision::Blockers {
                player: *player,
                can: self.can_block(*player),
                attackers: self
                    .combat
                    .as_ref()
                    .map(|c| {
                        c.attackers
                            .iter()
                            .filter(|(a, d)| *d == player && self.permanents.contains_key(*a))
                            .map(|(a, _)| *a)
                            .collect()
                    })
                    .unwrap_or_default(),
            },
            Waiting::Assign {
                player, source, to, ..
            } => Decision::Assign {
                player: *player,
                source: *source,
                power: self.power(*source),
                to: to.clone(),
                lethal: to.iter().map(|t| self.lethal(*source, *t)).collect(),
            },
            Waiting::Priority { player, .. } => Decision::Priority {
                player: *player,
                actions: self.actions(*player),
            },
            Waiting::Paying {
                player,
                spell,
                owed,
                paying,
            } => Decision::Pay {
                player: *player,
                spell: *spell,
                owed: self.payable_as(*player, *spell, *paying, owed),
                actions: self.payments_toward(*player, *spell, *paying, owed),
            },
            Waiting::ReturnCommander { owner, card, .. } => Decision::ReturnCommander {
                player: *owner,
                card: *card,
            },
            Waiting::LegendRule { player, among, .. } => Decision::LegendRule {
                player: *player,
                among: among.clone(),
            },
            Waiting::DiscardToEnter {
                player,
                card,
                filter,
                ..
            } => {
                let (legal, unsure) = self.in_hand_matching(*player, filter);
                Decision::DiscardToEnter {
                    player: *player,
                    card: *card,
                    legal,
                    unsure,
                }
            }
            Waiting::RevealOrEnterTapped {
                player,
                card,
                filter,
                ..
            } => {
                let (legal, unsure) = self.in_hand_matching(*player, filter);
                Decision::RevealOrEnterTapped {
                    player: *player,
                    card: *card,
                    legal,
                    unsure,
                }
            }
            Waiting::Mode { player, card, .. } => Decision::Mode {
                player: *player,
                card: *card,
                modes: self.choosable_modes(*player, *card),
            },
            Waiting::AbilityMode {
                player,
                card,
                object,
                ..
            } => Decision::AbilityMode {
                player: *player,
                card: *card,
                modes: self.choosable_ability_modes(*player, *object),
            },
            Waiting::TriggerMode { pending, .. } => Decision::TriggerMode {
                player: pending.controller,
                card: pending.source,
                ability: pending.ability,
                modes: self.choosable_trigger_modes(pending),
            },
            Waiting::AnnounceX { player, card, .. }
            | Waiting::SpellX { player, card, .. }
            | Waiting::CyclingX { player, card, .. } => Decision::AnnounceX {
                player: *player,
                card: *card,
            },
            Waiting::Gift { player, card, .. } => Decision::Gift {
                player: *player,
                card: *card,
                opponents: self.gift_opponents(*player),
            },
            Waiting::Kicker { player, card, .. } => Decision::Kicker {
                player: *player,
                card: *card,
                cost: match &self.runs_of(*card).optional {
                    Some(lower::OptionalCost::Kicker(cost, _)) => cost.clone(),
                    _ => unreachable!("only a kicker is asked so"),
                },
            },
            Waiting::Harmonize { player, card, .. } => Decision::Harmonize {
                player: *player,
                card: *card,
                creatures: self.harmonizers(*player),
            },
            Waiting::Teamwork {
                player,
                card,
                power,
                ..
            } => Decision::Teamwork {
                player: *player,
                card: *card,
                power: *power,
            },
            Waiting::Divide {
                player,
                card,
                slots,
                n,
                ..
            } => Decision::Divide {
                player: *player,
                card: *card,
                n: *n,
                among: self.divided_among(slots),
            },
            Waiting::Buyback { player, card, .. } => {
                let (cost, other) = self.runs_of(*card).buyback.clone().expect("a buyback");
                Decision::Buyback {
                    player: *player,
                    card: *card,
                    cost,
                    other,
                }
            }
            Waiting::Instead { player, card, .. } => {
                let lower::Additional { other, instead } = self
                    .runs_of(*card)
                    .additional
                    .clone()
                    .expect("an additional cost");
                Decision::Instead {
                    player: *player,
                    card: *card,
                    cost: instead.expect("mana it may be paid with instead"),
                    other,
                }
            }
            Waiting::ChooseCreatureType { player, card, .. } => Decision::ChooseCreatureType {
                player: *player,
                card: *card,
            },
            Waiting::ChooseColorEntering { player, card, .. } => Decision::ChooseColor {
                player: *player,
                card: *card,
                entering: true,
            },
            // CR 201.4: the name of any card.
            Waiting::ChooseNameEntering { player, card, .. } => Decision::ChooseName {
                player: *player,
                card: *card,
                filter: CardFilter(vec![Filter(Vec::new())]),
            },
            Waiting::EnterAsCopy {
                player,
                card,
                of,
                may,
                ..
            } => Decision::EnterAsCopy {
                player: *player,
                card: *card,
                of: of.clone(),
                may: *may,
            },
            Waiting::PayOrEnterTapped {
                player, card, life, ..
            } => Decision::PayOrEnterTapped {
                player: *player,
                card: *card,
                life: *life,
            },
            Waiting::Sacrifice {
                player,
                spell,
                count,
                filter,
                then,
            } => Decision::Sacrifice {
                player: *player,
                spell: *spell,
                count: *count,
                legal: self.sacrificable(*player, filter),
                why: match then {
                    AfterSacrifice::SpellRest | AfterSacrifice::Ability => Sacrificing::Cost,
                    AfterSacrifice::Resolving(_) | AfterSacrifice::Binding(..) => {
                        Sacrificing::Instruction
                    }
                    AfterSacrifice::Each(_) => Sacrificing::EachPlayer,
                },
            },
            Waiting::TapForCost {
                player,
                spell,
                need,
                filter,
                ..
            } => Decision::TapForCost {
                player: *player,
                spell: *spell,
                need: *need,
                legal: self.tappable(*player, filter),
            },
            Waiting::ReturnToHand {
                player,
                spell,
                returned,
                ..
            } => {
                let (count, legal) = self.returnable(*player, returned);
                Decision::ReturnToHand {
                    player: *player,
                    spell: *spell,
                    count,
                    legal,
                }
            }
            Waiting::PayCards {
                player,
                source,
                cards,
                ..
            } => {
                let (legal, unsure) = self.payable_cards(*player, cards);
                Decision::PayCards {
                    player: *player,
                    source: *source,
                    how: cards.how,
                    count: cards.count,
                    legal,
                    unsure,
                }
            }
            Waiting::PayLifeOr {
                player,
                life,
                pays_for,
                at,
            } => Decision::PayLifeOr {
                player: *player,
                card: at.what.card(),
                life: *life,
                ward: matches!(at.what, Instructions::Triggered(_, TriggerOf::Ward(_))),
                pays_for: *pays_for,
            },
            Waiting::PayUnless {
                player,
                owed,
                pays_for,
                at,
            } => Decision::PayUnless {
                player: *player,
                card: at.what.card(),
                owed: owed.clone(),
                pays_for: *pays_for,
                actions: self.payments(*player, owed),
            },
            Waiting::FlipCoin { player, at } => Decision::FlipCoin {
                player: *player,
                card: at.what.card(),
            },
            Waiting::PayEnergy { player, at } => Decision::PayEnergy {
                player: *player,
                card: at.what.card(),
                max: self.player(*player).energy,
            },
            Waiting::MayPayX { player, at, .. } => Decision::MayPayX {
                player: *player,
                card: at.what.card(),
            },
            Waiting::PayX {
                player, owed, at, ..
            } => Decision::PayX {
                player: *player,
                card: at.what.card(),
                owed: owed.clone(),
                actions: self.payments(*player, owed),
            },
            Waiting::Exert {
                player, declared, ..
            } => Decision::Exert {
                player: *player,
                can: self.exertable(declared),
            },
            Waiting::PayAttack { player, owed, .. } => Decision::PayAttack {
                player: *player,
                owed: owed.clone(),
                actions: self.payments(*player, owed),
            },
            Waiting::DiscardUnless { player, filter, at } => {
                let (legal, unsure) = self.discardable(*player, filter);
                Decision::DiscardUnless {
                    player: *player,
                    card: at.what.card(),
                    legal,
                    unsure,
                    ward: matches!(at.what, Instructions::Triggered(_, TriggerOf::Ward(_))),
                }
            }
            Waiting::SacrificeUnless {
                player,
                filter,
                power,
                at,
            } => Decision::SacrificeUnless {
                player: *player,
                card: at.what.card(),
                legal: self.sacrificable(*player, filter),
                power: *power,
            },
            Waiting::ReturnUnless {
                player,
                returned,
                at,
            } => {
                let (count, legal) = self.returnable(*player, returned);
                Decision::ReturnUnless {
                    player: *player,
                    card: at.what.card(),
                    count,
                    legal,
                }
            }
            Waiting::ChooseMana {
                player,
                options,
                resume,
            } => Decision::ChooseMana {
                player: *player,
                card: resume.what.card(),
                options: options.clone(),
            },
            Waiting::ChooseName {
                player,
                filter,
                resume,
            } => Decision::ChooseName {
                player: *player,
                card: resume.what.card(),
                filter: filter.clone(),
            },
            Waiting::FromOutside {
                player,
                filter,
                resume,
            } => Decision::FromOutside {
                player: *player,
                card: resume.what.card(),
                filter: filter.clone(),
            },
            Waiting::ChooseColor { player, resume, .. } => Decision::ChooseColor {
                player: *player,
                card: resume.what.card(),
                entering: false,
            },
            Waiting::ChangeTarget {
                player,
                spell,
                options,
                resume,
            } => Decision::ChangeTarget {
                player: *player,
                card: resume.what.card(),
                spell: *spell,
                options: options.clone(),
            },
            Waiting::ChooseDamageSource { player, of, resume } => {
                let (sources, elsewhere) = self.damage_sources(of);
                Decision::ChooseDamageSource {
                    player: *player,
                    card: resume.what.card(),
                    sources,
                    elsewhere,
                }
            }
            Waiting::CollectEvidence { player, n, resume } => {
                let (known, hidden) = self.evidence(*player, None);
                Decision::CollectEvidence {
                    player: *player,
                    card: resume.what.card(),
                    n: *n,
                    known,
                    hidden,
                }
            }
            Waiting::SearchNamed {
                player,
                whose,
                name,
                up_to,
                resume,
                ..
            } => {
                let q = self.player(*whose);
                let named = |zone: &Vector<CardId>| -> Vec<CardId> {
                    zone.iter()
                        .copied()
                        .filter(|c| self.card(*c).is_some_and(|t| t.has_name(name)))
                        .collect()
                };
                let hidden = |zone: &Vector<CardId>| -> Vec<CardId> {
                    zone.iter()
                        .copied()
                        .filter(|c| self.known(*c).is_none())
                        .collect()
                };
                Decision::SearchNamed {
                    player: *player,
                    card: resume.what.card(),
                    whose: *whose,
                    name: name.clone(),
                    up_to: *up_to,
                    graveyard: named(&q.graveyard),
                    hand: named(&q.hand),
                    library: named(&q.library),
                    hidden_hand: hidden(&q.hand),
                    hidden_library: hidden(&q.library),
                }
            }
            Waiting::Search {
                player,
                filter,
                goes,
                reveals,
                resume,
                ..
            } => {
                let library = &self.player(*player).library;
                let found = Self::found_already(resume);
                Decision::Search {
                    player: *player,
                    filter: filter.clone(),
                    reveals: *reveals,
                    goes: *goes,
                    known: library
                        .iter()
                        .copied()
                        .filter(|c| {
                            !found.contains(c)
                                && self
                                    .known(*c)
                                    .is_some_and(|k| k.found_by(filter, goes.enters()) == Ok(true))
                        })
                        .collect(),
                    hidden: library.iter().filter(|c| self.known(**c).is_none()).count(),
                }
            }
        }
    }

    /// The cards of `p`'s hand `filter` matches, which they may discard
    /// (CR 701.9a), and how many cards of it are hidden.
    /// The cards of `p`'s a cost may take, and the hidden cards of a hand
    /// or graveyard that might be among them.
    pub(super) fn payable_cards<C>(
        &self,
        p: PlayerId,
        cards: &lower::CardsPaid<C>,
    ) -> (Vec<CardId>, usize) {
        match cards.how {
            lower::PaidWith::Discard | lower::PaidWith::ExileFromHand => {
                self.discardable(p, &cards.filter)
            }
            // A hidden card there (`presume_graveyard_inert`) may be one,
            // as a hidden card in a hand may be one to discard.
            lower::PaidWith::ExileFromGraveyard => {
                let graveyard = &self.player(p).graveyard;
                (
                    graveyard
                        .iter()
                        .copied()
                        .filter(|c| {
                            self.known(*c)
                                .and_then(|k| k.printed.as_ref())
                                .is_some_and(|ch| cards.filter.matches(ch))
                        })
                        .collect(),
                    graveyard
                        .iter()
                        .filter(|c| self.known(**c).is_none())
                        .count(),
                )
            }
        }
    }

    /// The cards of `p`'s graveyard, but `except`, that collecting evidence
    /// may exile, each with its mana value (CR 701.59a), and how many
    /// there are no one named, whose mana values are unknown.
    pub(super) fn evidence(
        &self,
        p: PlayerId,
        except: Option<CardId>,
    ) -> (Vec<(CardId, u32)>, usize) {
        let mut known = Vec::new();
        let mut hidden = 0;
        for c in self
            .player(p)
            .graveyard
            .iter()
            .filter(|c| Some(**c) != except)
        {
            match self.known(*c).and_then(|k| k.printed.as_ref()) {
                Some(ch) => known.push((*c, ch.mana_value)),
                None => hidden += 1,
            }
        }
        (known, hidden)
    }

    /// Whether the card a dies trigger's source became is still in its
    /// owner's graveyard, the same object (CR 400.7e), not one that left
    /// and came back.
    pub(super) fn died_card_still(&self, at: &Resuming) -> bool {
        let card = at.what.card();
        let became = at.object.and_then(|o| self.died_as.get(&o));
        self.player(self.owner(card)).graveyard.contains(&card)
            && became.is_some()
            && self.graveyard_stamps.get(&card) == became
    }

    pub(super) fn discardable(&self, p: PlayerId, filter: &CardFilter) -> (Vec<CardId>, usize) {
        let hand = &self.player(p).hand;
        let legal = hand
            .iter()
            .copied()
            .filter(|c| {
                self.known(*c)
                    .and_then(|k| k.printed.as_ref())
                    .is_some_and(|ch| filter.matches(ch))
            })
            .collect();
        (
            legal,
            hand.iter().filter(|c| self.known(**c).is_none()).count(),
        )
    }

    /// CR 701.68a: the creatures `p` controls, which a blight of theirs
    /// puts its counters on one of.
    pub(super) fn blightable(&self, p: PlayerId) -> Vec<ObjectId> {
        self.characteristics()
            .iter()
            .filter(|(_, c)| c.controller == p && c.is(CardType::Creature))
            .map(|(o, _)| *o)
            .collect()
    }

    /// The permanents `p` controls that `filter` matches, which they may
    /// sacrifice (CR 701.21a).
    pub(super) fn sacrificable(&self, p: PlayerId, filter: &Filter) -> Vec<ObjectId> {
        let all = self.characteristics();
        all.iter()
            .filter(|(o, c)| {
                c.controller == p
                    && filter.matches(&Seen {
                        id: **o,
                        chars: c,
                        source: ObjectId(u32::MAX),
                        source_chars: c,
                        source_attached_to: None,
                        source_chosen: None,
                        token: self.battlefield.objects[*o].token,
                        counters: &self.battlefield.objects[*o].counters,
                        tapped: self.permanents.get(*o).map(|p| p.tapped),
                        attacking: self.battlefield.attacking.contains(*o),
                        blocking: self.battlefield.blocking.contains(*o),
                        source_defending: None,
                    })
            })
            .map(|(o, _)| *o)
            .collect()
    }

    /// Whether `filter` matches this card, which must be known and one the
    /// engine can put onto the battlefield.
    pub(super) fn finds(&self, c: CardId, filter: &CardFilter) -> bool {
        self.known(c)
            .is_some_and(|k| k.found_by(filter, true) == Ok(true))
    }
}
