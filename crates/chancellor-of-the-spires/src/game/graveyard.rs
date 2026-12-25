//! A player's graveyard, whose cards leave it only as a `LeftGraveyard`
//! the game announces ([`super::Game::left_graveyard`]): "whenever one or
//! more cards leave your graveyard" triggers on every way out (CR 603.2,
//! 603.10a), and a way out the game forgot to announce would miss it with
//! nothing to say so. The vector is private to this module, so no other
//! code can take a card out of it any other way.

use std::ops::Deref;

use imbl::Vector;

use super::CardId;
use crate::vector::Keep;

#[derive(Clone, Debug, Default)]
pub(super) struct Graveyard(Vector<CardId>);

impl Deref for Graveyard {
    type Target = Vector<CardId>;
    fn deref(&self) -> &Vector<CardId> {
        &self.0
    }
}

impl<'a> IntoIterator for &'a Graveyard {
    type Item = &'a CardId;
    type IntoIter = <&'a Vector<CardId> as IntoIterator>::IntoIter;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl Graveyard {
    pub(super) fn push_back(&mut self, c: CardId) {
        self.0.push_back(c);
    }

    /// The cards `gone` matches, taken out in graveyard order.
    pub(super) fn take(&mut self, mut gone: impl FnMut(&CardId) -> bool) -> LeftGraveyard {
        let left: Vec<CardId> = self.0.iter().copied().filter(|c| gone(c)).collect();
        self.0.keep(|c| !left.contains(c));
        LeftGraveyard(left)
    }

    /// One card, if it is here.
    pub(super) fn take_card(&mut self, c: CardId) -> LeftGraveyard {
        self.take(|x| *x == c)
    }

    pub(super) fn take_all(&mut self) -> LeftGraveyard {
        LeftGraveyard(std::mem::take(&mut self.0).into_iter().collect())
    }
}

/// Cards taken out of one player's graveyard together: one event (CR
/// 603.2c), however many.
#[must_use = "cards that left a graveyard are announced: Game::left_graveyard"]
#[derive(Debug)]
pub(super) struct LeftGraveyard(Vec<CardId>);

impl LeftGraveyard {
    /// The cards, for a way out that isn't a card leaving a graveyard as
    /// a trigger reads one: a token or a copy of a card ceasing to exist
    /// there (CR 704.5d, 704.5e), which is no card, or a player leaving the
    /// game with all they own (CR 800.4a), whose "your graveyard" is gone
    /// with them. `why` says which, for the reader.
    pub(super) fn unannounced(self, _why: &'static str) -> Vec<CardId> {
        self.0
    }

    /// The cards, already announced as they began to leave: Replenish's,
    /// announced together before the first enters (`left_graveyard_together`).
    pub(super) fn announced_before(self) -> Vec<CardId> {
        self.0
    }

    /// The cards, once announced. Only `Game::left_graveyard` calls it.
    pub(super) fn into_announced(self) -> Vec<CardId> {
        self.0
    }
}
