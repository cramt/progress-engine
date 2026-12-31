//! Zones, and where "put" and "return" send things.

use super::*;

pub(super) fn zone(p: &mut P) -> Option<Zone> {
    alt!(p;
        |p| p.words("a graveyard").map(|_| Zone::AGraveyard),
        |p| p.words("a single graveyard").map(|_| Zone::SingleGraveyard),
        // "target cards from graveyards": from any one, as "a graveyard" says.
        |p| p.word("graveyards").map(|_| Zone::AGraveyard),
        |p| p.word("libraries").map(|_| Zone::ALibrary),
        |p| p.words("outside the game").map(|_| Zone::OutsideTheGame),
        |p| { let w = whose(p)?; p.words("starting deck")?; Some(Zone::StartingDeck(w)) },
        |p| p.one_of(&["all graveyards", "each graveyard"]).map(|_| Zone::Graveyard(Player::Each)),
        |p| { p.words("anywhere other than")?; zone(p).map(|z| Zone::AnywhereOtherThan(Box::new(z))) },
        |p| p.word("anywhere").map(|_| Zone::Anywhere),
        |p| p.words("exile").map(|_| Zone::Exile),
        |p| p.words("the battlefield").map(|_| Zone::Battlefield),
        |p| p.words("the command zone").map(|_| Zone::CommandZone),
        |p| p.words("the stack").map(|_| Zone::Stack),
        |p| { p.words("the top of")?; let w = whose(p)?; p.word("library")?; Some(Zone::TopOfLibrary(w)) },
        |p| { p.words("the bottom of")?; let w = whose(p)?; p.word("library")?; Some(Zone::BottomOfLibrary(w)) },
        |p| {
            let w = whose(p)?;
            alt!(p;
                |p| p.word("graveyard").map(|_| Zone::Graveyard(w.clone())),
                |p| p.word("graveyards").map(|_| Zone::Graveyard(w.clone())),
                |p| p.word("hand").map(|_| Zone::Hand(w.clone())),
                |p| p.word("hands").map(|_| Zone::Hand(w.clone())),
                |p| p.word("library").map(|_| Zone::Library(w.clone())),
            )
        },
    )
}

/// "your hand or graveyard" (Danitha, Benalia's Hope): two of one
/// player's zones, the possessive said once ([hand-or-graveyard]).
pub(super) fn one_players_zones(p: &mut P) -> Option<Zone> {
    // Only "your": "from that player's graveyard or hand" (Memory Leak)
    // is said after "choose", where the renderer says "in", not "from".
    p.word("your")?;
    let w = Player::You;
    let kind = |p: &mut P| {
        alt!(p;
            |p| p.word("graveyard").map(|_| Zone::Graveyard(w.clone())),
            |p| p.word("hand").map(|_| Zone::Hand(w.clone())),
            |p| p.word("library").map(|_| Zone::Library(w.clone())),
        )
    };
    let a = kind(p)?;
    p.word("or")?;
    let b = kind(p)?;
    (a != b).then(|| Zone::AnyOf(vec![a, b]))
}

pub(super) fn owners_hand(p: &mut P) -> Option<Zone> {
    alt!(p;
        |p| p.words("its owner 's hand").map(|_| Zone::OwnersHand),
        |p| p.words("their owner 's hand").map(|_| Zone::OwnersHand),
        |p| p.words("their owners ' hands").map(|_| Zone::OwnersHand),
        |p| p.words("their owners 's hands").map(|_| Zone::OwnersHand),
        |p| p.words("their owners hands").map(|_| Zone::OwnersHand),
        |p| p.words("your hand").map(|_| Zone::Hand(Player::You)),
    )
}

#[derive(Clone)]
pub(super) struct Dest {
    zone: Zone,
    tapped: bool,
    transformed: bool,
    under: Option<Player>,
}

impl Dest {
    pub(super) fn to(zone: Zone) -> Self {
        Dest {
            zone,
            tapped: false,
            transformed: false,
            under: None,
        }
    }

    pub(super) fn zone(self) -> Zone {
        self.zone
    }

    pub(super) fn zone_ref(&self) -> &Zone {
        &self.zone
    }

    pub(super) fn moving(self, what: Objects, from: Option<Zone>, order: Option<Order>) -> Effect {
        Effect::Move {
            what,
            from,
            to: self.zone,
            tapped: self.tapped,
            transformed: self.transformed,
            under: self.under,
            order,
        }
    }
}

/// Where "put"/"return" sends something.
pub(super) fn destination(p: &mut P) -> Option<Dest> {
    alt!(p;
        |p| {
            p.words("the battlefield")?;
            let tapped = p.attempt(|p| p.word("tapped")).is_some();
            let transformed = p.attempt(|p| {
                if tapped {
                    p.attempt(|p| p.word("and"));
                }
                p.word("transformed")
            }).is_some();
            let under = p.attempt(|p| alt!(p;
                |p| p.words("under your control").map(|_| Player::You),
                |p| p.one_of(&["under its owner 's control", "under their owners ' control", "under their owner 's control", "under his owner 's control", "under her owner 's control"]).map(|_| Player::OwnerOf(Box::new(antecedent()))),
            ));
            let tapped = tapped || p.attempt(|p| p.word("tapped")).is_some();
            Some(Dest { zone: Zone::Battlefield, tapped, transformed, under })
        },
        |p| owners_hand(p).map(Dest::to),
        |p| p.words("its owner 's graveyard").map(|_| Dest::to(Zone::OwnersGraveyard)),
        |p| {
            p.words("its owner 's library")?;
            let n = ordinal(p)?;
            p.words("from the top")?;
            Some(Dest::to(Zone::OwnersLibraryNthFromTop(n)))
        },
        |p| p.words("their owners ' graveyards").map(|_| Dest::to(Zone::OwnersGraveyard)),
        // "put all cards exiled with this enchantment into their owner's
        // graveyard" (Duplicity): each card's own owner, as "their owner's
        // hand" is ([owners-zone-their]).
        |p| p.words("their owner 's graveyard").map(|_| Dest::to(Zone::OwnersGraveyard)),
        |p| p.words("the top of its owner 's library").map(|_| Dest::to(Zone::OwnersLibraryTop)),
        |p| p.words("the bottom of its owner 's library").map(|_| Dest::to(Zone::OwnersLibraryBottom)),
        |p| p.words("its owner 's library").map(|_| Dest::to(Zone::OwnersLibraryTop)),
        // "put that card on top": of the library it was searched or looked
        // at in, which is always its owner's.
        |p| p.word("top").map(|_| Dest::to(Zone::OwnersLibraryTop)),
        |p| zone(p).map(Dest::to),
    )
}

/// A preposition and where it puts something. "On top of" and "on the
/// bottom of" say which end of a library, so they are read with it.
pub(super) fn put_to(p: &mut P) -> Option<Dest> {
    alt!(p;
        // "on their choice of the top or bottom of their library"; "on your
        // choice of …" when you put it (Hinder): the choice is always the
        // putting player's, so the possessive only agrees with them.
        |p| {
            p.word("on")?;
            p.one_of(&["their", "your"])?;
            p.words("choice of the top or bottom of")?;
            let w = whose(p)?;
            p.word("library")?;
            Some(Dest::to(Zone::TopOrBottomOfLibrary(w)))
        },
        |p| { p.words("on top of")?; library_end(p, true) },
        |p| { p.words("on the bottom of")?; library_end(p, false) },
        // "Put the rest on the bottom": of the library they were looked at
        // in, as "on top" is.
        |p| p.words("on the bottom").map(|_| Dest::to(Zone::OwnersLibraryBottom)),
        |p| { p.one_of(&["onto", "into", "on"])?; destination(p) },
    )
}

fn library_end(p: &mut P, top: bool) -> Option<Dest> {
    let zone = alt!(p;
        // "on the bottom of that library" (Gonti, Lord of Luxury): the one
        // named before, whose owner "their" names ([that-library]).
        |p| p.words("that library").map(|_| if top { Zone::TopOfLibrary(Player::That) } else { Zone::BottomOfLibrary(Player::That) }),
        |p| p.one_of(&["its owner 's library", "their owner 's library", "their owners ' libraries"]).map(|_| if top { Zone::OwnersLibraryTop } else { Zone::OwnersLibraryBottom }),
        |p| {
            let w = whose(p)?;
            p.one_of(&["library", "libraries"])?;
            Some(if top { Zone::TopOfLibrary(w) } else { Zone::BottomOfLibrary(w) })
        },
    )?;
    Some(Dest::to(zone))
}

pub(super) fn order(p: &mut P) -> Option<Order> {
    alt!(p;
        |p| p.words("in any order").map(|_| Order::Any),
        |p| p.words("in a random order").map(|_| Order::Random),
    )
}
