//! A permanent entering the battlefield (CR 614.12), as itself,
//! with choices made as it enters, or as a copy (CR 707.2).

use super::*;

impl Game {
    pub(super) fn proceed(&mut self, then: Then) {
        match then {
            Then::Priority(p) => self.give_priority(p, 0),
            Then::Resume(at) => self.follow(*at),
        }
    }

    /// The card enters the battlefield under `controller`'s control,
    /// tapped if the instruction putting it there says so or its own
    /// replacement effect does, then `then`. Which of those apply is read
    /// off the permanent as it would exist on the battlefield (CR 614.12),
    /// so a land that enters having lost its abilities enters untapped.
    pub(super) fn enter(
        &mut self,
        card: CardId,
        controller: PlayerId,
        put_tapped: bool,
        then: Then,
    ) {
        // CR 707.5, 614.12: entering as a copy is chosen first, since the
        // copy's text is what the rest of how it enters is read from; the
        // order is its controller's to choose (CR 616.1), and this is the
        // one the copy's own replacement effects need.
        if let Some((a, of)) = self.as_copy(card, controller) {
            let (may, copy_tapped, except) = (a.may, a.tapped, a.except.clone());
            if !of.is_empty() {
                self.waiting = Waiting::EnterAsCopy {
                    player: controller,
                    card,
                    of,
                    may,
                    tapped: put_tapped,
                    copy_tapped,
                    except,
                    then,
                };
                return;
            }
        }
        self.enter_as_itself(card, controller, put_tapped, then);
    }

    /// `enter`, once whether it enters as a copy is settled.
    pub(super) fn enter_as_itself(
        &mut self,
        card: CardId,
        controller: PlayerId,
        put_tapped: bool,
        then: Then,
    ) {
        let HowEnters {
            tapped,
            pays,
            discard,
            reveals,
        } = self.entering(card, controller);
        let tapped = tapped || put_tapped;
        if let Some(filter) = discard {
            self.waiting = Waiting::DiscardToEnter {
                player: controller,
                card,
                filter,
                tapped,
                then,
            };
            return;
        }
        match pays {
            // CR 614.12a: the choice is made before it enters. Paying is
            // a choice even when something else has it enter tapped.
            Some(life) if self.player(controller).life >= life as i32 => {
                self.waiting = Waiting::PayOrEnterTapped {
                    player: controller,
                    card,
                    life,
                    tapped,
                    then,
                };
            }
            // CR 119.4: unable to pay the life, so nothing to choose.
            Some(_) => self.place(card, controller, true, then),
            // CR 614.12a: the choice is made before it enters, among the
            // cards in hand, by their types. A card whose type line the
            // engine can't read may be one to reveal or not.
            None => match reveals {
                Some(_)
                    if self
                        .player(controller)
                        .hand
                        .iter()
                        .any(|c| self.known(*c).is_some_and(|k| k.printed.is_none())) =>
                {
                    self.halted = Some(Rejected::Refused {
                        card: self.face_name(card).unwrap_or("a land").to_string(),
                        refusal: Unrunnable::new(
                            "RevealOrEnterTapped with an unread card in hand",
                            "may reveal a card from the hand by its types, and the type line \
                             of one there is one the engine can't read",
                        ),
                    });
                }
                Some(filter) => {
                    self.waiting = Waiting::RevealOrEnterTapped {
                        player: controller,
                        card,
                        filter,
                        tapped,
                        then,
                    };
                }
                None => self.place(card, controller, tapped, then),
            },
        }
    }

    /// The cards in `player`'s hand `filter` matches, by their printed
    /// characteristics, and how many cards there are hidden, which it may
    /// or may not match.
    pub(super) fn in_hand_matching(
        &self,
        player: PlayerId,
        filter: &CardFilter,
    ) -> (Vec<CardId>, usize) {
        let hand = &self.player(player).hand;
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

    /// Which of the card's own replacement effects on how it enters apply,
    /// read off the permanent as it would exist on the battlefield (CR
    /// 614.12): whether one has it enter tapped, and the life one offers to
    /// pay instead. A condition counts the permanents its controller
    /// controls, never itself, since it isn't on the battlefield yet.
    pub(super) fn entering(&self, card: CardId, controller: PlayerId) -> HowEnters {
        let runs = self.runs_of(card);
        let mut chars = runs.lowered.chars.clone();
        chars.controller = controller;
        let mut would = self.layer_state();
        let id = would.enter(chars, runs.lowered.statics.clone());
        self.read_this_turn(&mut would);
        let now = characteristics(&would);
        let me = &now[&id];
        let holds = |cond: &YouControl| {
            let n = now
                .iter()
                .filter(|(o, c)| {
                    **o != id
                        && c.controller == controller
                        && cond.any_of.iter().any(|f| {
                            f.matches(&Seen {
                                id: **o,
                                chars: c,
                                source: id,
                                source_chars: me,
                                source_attached_to: None,
                                source_chosen: None,
                                token: would.objects[*o].token,
                                counters: &would.objects[*o].counters,
                                tapped: None,
                                attacking: would.attacking.contains(*o),
                                blocking: would.blocking.contains(*o),
                                source_defending: self.defending(id),
                            })
                        })
                })
                .count();
            cond.count.holds(n as u32)
        };
        let mut how = HowEnters::default();
        for (n, e) in &runs.enters {
            if !me.abilities.contains(&Ability::Unread(*n)) {
                continue;
            }
            match e {
                Enters::Tapped | Enters::ChooseColor { tapped: true, .. } => how.tapped = true,
                Enters::TappedUnless(cond) => how.tapped |= !holds(cond),
                Enters::TappedIf(cond) => how.tapped |= holds(cond),
                Enters::TappedUnlessPaysLife(life) => how.pays = Some(*life),
                Enters::TappedUnlessReveals(f) => how.reveals = Some(f.clone()),
                Enters::DiscardOrGraveyard(f) => how.discard = Some(f.clone()),
                Enters::WithCounters(..)
                | Enters::WithCountersIf { .. }
                | Enters::WithCountersX(_)
                | Enters::WithCountersPerCard { .. }
                | Enters::WithCountersSpent { .. }
                | Enters::WithCountersOver { .. }
                | Enters::ChooseCreatureType
                | Enters::ChooseName
                | Enters::ChooseColor { tapped: false, .. }
                | Enters::Prepared
                | Enters::AsCopy(_) => {}
            }
        }
        how
    }

    /// Whether a permanent on the battlefield has the object about to enter
    /// enter tapped (CR 614.1d), judged by its characteristics as it would
    /// exist there (CR 614.12): Authority of the Consuls' "Creatures your
    /// opponents control enter tapped." Only effects that already exist
    /// apply (CR 614.12), so the source is read as it is before the object
    /// enters, without that object's statics, and a permanent the same
    /// instruction put onto the battlefield with it is none.
    pub(super) fn tapped_by_others(
        &self,
        chars: &Chars,
        statics: &[crate::model::StaticAbility],
        token: bool,
    ) -> bool {
        // No instruction putting several onto the battlefield at once:
        // zero: then none entered with this one
        let batch = self.entering.as_deref().unwrap_or_default();
        let sources: Vec<(ObjectId, &Filter, u16)> = self
            .permanents
            .iter()
            .filter(|(id, _)| !batch.contains(id))
            .filter_map(|(id, perm)| match self.known(perm.card).map(|k| &k.runs) {
                Some(Ok(runs)) => Some((id, runs)),
                // A face-down permanent has no abilities (CR 708.2a), and a
                // copy whose values don't run was refused as it was made.
                _ => None,
            })
            .flat_map(|(id, runs)| runs.taps_entering.iter().map(|(n, f)| (*id, f, *n)))
            .collect();
        if sources.is_empty() {
            return false;
        }
        let before = self.characteristics();
        let mut would = self.layer_state();
        let id = if token {
            would.create_token(chars.clone(), statics.to_vec())
        } else {
            would.enter(chars.clone(), statics.to_vec())
        };
        self.read_this_turn(&mut would);
        let me = &characteristics(&would)[&id];
        sources.into_iter().any(|(src, filter, n)| {
            let source_chars = &before[&src];
            source_chars.abilities.contains(&Ability::Unread(n))
                && filter.matches(&Seen {
                    id,
                    chars: me,
                    source: src,
                    source_chars,
                    source_attached_to: self.battlefield.objects[&src].attached_to,
                    source_chosen: self.battlefield.objects[&src].chosen_type.as_ref(),
                    token,
                    // Not the counters it would enter with (CR 614.12),
                    // which it has none of here: `taps_entering` is lowered
                    // by `objects`, which refuses a filter over counters, so
                    // this filter never reads them.
                    counters: &would.objects[&id].counters,
                    tapped: None,
                    attacking: false,
                    blocking: false,
                    source_defending: self.defending(src),
                })
        })
    }

    /// What Luxknight Breacher's or Prime Speaker Zegana's count comes to
    /// as the permanent enters (`Enters::WithCountersOver`): over the
    /// permanents on the battlefield `over` matches, read against the
    /// entering one as it would exist there (CR 614.12), never itself or
    /// one entering with it (CR 603.6d). `chosen` is the creature type it
    /// chose as it enters, if it did (CR 614.12a), which "of the chosen
    /// type" reads.
    pub(super) fn count_entering(
        &self,
        chars: &Chars,
        statics: &[crate::model::StaticAbility],
        token: bool,
        chosen: Option<&Subtype>,
        over: &Filter,
        greatest_power: bool,
    ) -> u32 {
        // No instruction putting several onto the battlefield at once:
        // zero: then none entered with this one
        let batch = self.entering.as_deref().unwrap_or_default();
        // The others as they are, before its own statics could apply to
        // them: those apply once it is on the battlefield (CR 614.12).
        let before = self.characteristics();
        let mut would = self.layer_state();
        let id = if token {
            would.create_token(chars.clone(), statics.to_vec())
        } else {
            would.enter(chars.clone(), statics.to_vec())
        };
        self.read_this_turn(&mut would);
        let me = &characteristics(&would)[&id];
        let matching = before.iter().filter(|(o, c)| {
            !batch.contains(*o)
                && over.matches(&Seen {
                    id: **o,
                    chars: c,
                    source: id,
                    source_chars: me,
                    source_attached_to: None,
                    source_chosen: chosen,
                    token: self.battlefield.objects[*o].token,
                    counters: &self.battlefield.objects[*o].counters,
                    tapped: self.permanents.get(*o).map(|p| p.tapped),
                    attacking: self.battlefield.attacking.contains(*o),
                    blocking: self.battlefield.blocking.contains(*o),
                    source_defending: None,
                })
        });
        if greatest_power {
            // CR 107.1b: a negative greatest power gives no counters.
            matching
                .filter_map(|(_, c)| c.pt.map(|pt| pt.power))
                .max()
                .map_or(0, |p| p.max(0) as u32) // zero: the greatest power among none can't be determined, and CR 107.2 uses 0
        } else {
            matching.count() as u32
        }
    }

    /// Whether the card's own "as this enters, choose a creature type" or
    /// "… choose a card name" applies as it would enter (CR 614.12).
    pub(super) fn chooses_as_enters(&self, card: CardId, controller: PlayerId) -> bool {
        self.chooses(card, controller, &Enters::ChooseCreatureType)
            || self.chooses(card, controller, &Enters::ChooseName)
            || self.chooses_color(card, controller).is_some()
    }

    /// The colors the card's own "as this enters, choose a color" may name,
    /// if it applies as it would enter (CR 614.12).
    pub(super) fn chooses_color(&self, card: CardId, controller: PlayerId) -> Option<Vec<Color>> {
        let choice = self
            .runs_of(card)
            .enters
            .values()
            .find(|e| matches!(e, Enters::ChooseColor { .. }))?;
        let Enters::ChooseColor { colors, .. } = choice else {
            unreachable!("found above")
        };
        self.chooses(card, controller, choice)
            .then(|| colors.clone())
    }

    /// Whether the card's own `choice` applies as it would enter (CR
    /// 614.12).
    pub(super) fn chooses(&self, card: CardId, controller: PlayerId, choice: &Enters) -> bool {
        let runs = self.runs_of(card);
        if !runs.enters.values().any(|e| e == choice) {
            return false;
        }
        let mut chars = runs.lowered.chars.clone();
        chars.controller = controller;
        let mut would = self.layer_state();
        let id = would.enter(chars, runs.lowered.statics.clone());
        self.read_this_turn(&mut would);
        let me = &characteristics(&would)[&id];
        runs.enters
            .iter()
            .any(|(n, e)| e == choice && me.abilities.contains(&Ability::Unread(*n)))
    }

    /// The card's own "enter as a copy of", if it applies as it would
    /// enter (CR 614.12), and the permanents it may copy: those its filter
    /// matches but face-down ones, whose copiable values no text gives
    /// (CR 707.2) and which nothing here copies.
    pub(super) fn as_copy(
        &self,
        card: CardId,
        controller: PlayerId,
    ) -> Option<(&AsCopy, Vec<ObjectId>)> {
        let runs = self.runs_of(card);
        let mut chars = runs.lowered.chars.clone();
        chars.controller = controller;
        let mut would = self.layer_state();
        let id = would.enter(chars, runs.lowered.statics.clone());
        self.read_this_turn(&mut would);
        let now = characteristics(&would);
        let me = &now[&id];
        let a = runs.enters.iter().find_map(|(n, e)| match e {
            Enters::AsCopy(a) if me.abilities.contains(&Ability::Unread(*n)) => Some(a),
            _ => None,
        })?;
        let of = now
            .iter()
            .filter(|(o, c)| {
                **o != id
                    && self.permanents.get(*o).is_some_and(|p| !p.face_down)
                    && a.of.matches(&Seen {
                        id: **o,
                        chars: c,
                        source: id,
                        source_chars: me,
                        source_attached_to: None,
                        source_chosen: None,
                        token: would.objects[*o].token,
                        counters: &would.objects[*o].counters,
                        tapped: None,
                        attacking: would.attacking.contains(*o),
                        blocking: would.blocking.contains(*o),
                        source_defending: self.defending(id),
                    })
            })
            .map(|(o, _)| *o)
            .collect();
        Some((a, of))
    }

    /// A permanent's copiable values (CR 707.2): those a copy effect gave
    /// it, or its card's face up (CR 707.8); `None` for a face-down one.
    pub(super) fn copiable(&self, o: ObjectId) -> Option<Arc<Known>> {
        let perm = self.permanents.get(&o).filter(|p| !p.face_down)?;
        self.known_arc(perm.card).cloned()
    }

    /// The card becomes a copy of `copied`, with the exceptions (CR 707.9):
    /// "except it has this ability" adds the line of the ability making
    /// the copy, `this`, to the copied rules text (CR 707.9a). A copy of a
    /// copy has what the copy has (CR 707.3). One whose exceptions can't
    /// be made, or whose copiable values with them the engine can't run,
    /// is no copy, and why is the error.
    pub(super) fn make_copy(
        &mut self,
        card: CardId,
        copied: &Arc<Known>,
        except: &[lower::Except],
        this: Option<&str>,
    ) -> Result<(), Unrunnable> {
        let values = excepted(copied, except, this)?;
        self.copies.push_back(values);
        self.cards[card.0 as usize].copy = Some(CopyId(self.copies.len() as u32 - 1));
        Ok(())
    }

    /// Embalm or eternalize resolving: a token copy of the ability's source
    /// card, which its cost exiled, as that card's copiable values are
    /// with the keyword's exceptions (CR 702.128a, 702.129a, 707.9b).
    pub(super) fn create_copy_of_card(&mut self, at: &Resuming, except: &[lower::Except]) {
        let source = at.what.card();
        let Some(copied) = self.known_arc(source).cloned() else {
            unreachable!("only a known card's ability resolves")
        };
        if self.refuse_doubled_token(at.controller, &copied.text.name) {
            return;
        }
        let values = match excepted(&copied, except, None) {
            Ok(v) => v,
            Err(refusal) => {
                self.halted = Some(Rejected::Refused {
                    card: copied.text.name.clone(),
                    refusal,
                });
                return;
            }
        };
        self.entering.get_or_insert_with(Vec::new);
        self.cards.push_back(CardEntry {
            owner: at.controller,
            commander: false,
            made: Made::Token,
            face: Face::One(values),
            copy: None,
        });
        let card = CardId(self.cards.len() as u32 - 1);
        self.arrive(card, at.controller, false);
        self.created += 1;
        self.entered();
    }
}

impl Game {
    /// CR 508.4: a card of `player`'s hand put onto the battlefield
    /// attacking, as the resolving instruction goes on: it attacks what its
    /// controller chooses as it enters, a defending player, a planeswalker
    /// one controls or a battle one protects, and is never declared an
    /// attacker. With one defending player, no planeswalker of theirs and
    /// no battle there is nothing to choose; a choice as it enters (a copy, a
    /// shock land's life, a name) is one the game can't stop for there, as
    /// `Effect::SelfFromExileAttacking` refuses. Outside its controller's
    /// combat it enters, attacking nothing.
    pub(super) fn put_attacking(
        &mut self,
        card: CardId,
        player: PlayerId,
        put_tapped: bool,
        resume: Resuming,
    ) {
        let defending: Vec<PlayerId> = (0..self.players.len())
            .map(|q| PlayerId(q as u8))
            .filter(|q| *q != player && !self.player(*q).left)
            .collect();
        let battle = self
            .permanents
            .values()
            .any(|perm| perm.protector.is_some_and(|q| defending.contains(&q)));
        let chars = self.characteristics();
        let planeswalker = chars
            .values()
            .any(|c| c.is(CardType::Planeswalker) && defending.contains(&c.controller));
        let how = self.entering(card, player);
        let chooses = defending.len() > 1
            || battle
            || planeswalker
            || how.chooses()
            || self.chooses_as_enters(card, player)
            || self.as_copy(card, player).is_some();
        if chooses {
            self.halted = Some(Rejected::Refused {
                card: self.face_name(card).unwrap_or("a card").to_string(),
                refusal: Unrunnable::new(
                    "a card put from a hand attacking with a choice as it enters",
                    "puts a card from a hand onto the battlefield attacking, and what it \
                     attacks or how it enters is a choice the game can't stop for there \
                     (CR 508.4)",
                ),
            });
            return;
        }
        self.players[player.0 as usize].hand.keep(|x| *x != card);
        self.entering.get_or_insert_with(Vec::new);
        self.arrive(card, player, put_tapped || how.tapped);
        // A refused arrival entered nothing.
        if self.halted.is_some() {
            self.entered();
            return;
        }
        if let Some(q) = defending.first() {
            let id = *self
                .entering
                .as_ref()
                .and_then(|b| b.last())
                .expect("it just entered");
            self.enter_attacking(id, player, *q);
        }
        self.entered();
        self.follow(resume);
    }
}
