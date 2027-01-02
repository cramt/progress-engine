//! A live feed's frames, one after another: the card found, hashed and looked
//! up, and the outline kept so the next frame of the same card skips finding it.

use crate::detect::detect;
use crate::geom::Quad;
use crate::image::{Frame, Pyramid};
use crate::index::{Index, Nearest, Printing};
use crate::phash::hash;

/// A fresh find is a card when its hash is at most this far from the card's
/// and this much nearer it than any other card's. Out of 256 bits: an
/// unrelated card sits near 128.
const DISTANCE: u32 = 48;
const MARGIN: u32 = 16;
/// The outline carried over from the last frame was already a card, so the
/// same card in it is believed on a little less.
const TRACKED_DISTANCE: u32 = 56;
const TRACKED_MARGIN: u32 = 10;
/// A printing is named only when it is this much nearer than every other
/// printing of the same painting. Those differ by a set symbol, a copyright
/// line or a border, which a harmed frame easily swamps.
const DECISIVE: u32 = 16;
/// Another painting's image this close to the best is one the frame does not
/// tell apart from it either.
const OTHER_ART_SLACK: u32 = 8;
/// An outline off by a few pixels hashes a card badly, so the likeliest few
/// are nudged, one side at a time, towards the nearest cards' hashes: each
/// side along its normal by these shares of the card, then half as far, then
/// half again.
const REFINED: usize = 3;
const NUDGES: [f32; 5] = [-0.03, -0.015, 0.015, 0.03, 0.05];
const NUDGE_PASSES: usize = 3;
/// How many of the nearest hashes the nudging aims for. Aiming at the whole
/// index would cost a lookup a nudge; these are where the card is anyway.
const TARGETS: usize = 20;
/// Worse than this, the outline is not of a card in the index.
const REFINE_FROM: u32 = 100;

pub struct Scanner {
    index: Index,
    tracked: Option<Quad>,
}

/// What one frame held.
#[derive(Debug)]
pub enum Answer {
    /// Nothing card-shaped.
    Nothing,
    /// Something card-shaped whose hash is no card's, or near two: where a
    /// slower, surer reader would look.
    Unsure {
        quad: Quad,
        nearest: Nearest,
    },
    Card(Card),
}

#[derive(Debug)]
pub struct Card {
    pub quad: Quad,
    /// The index entry it matched, whose name is the card's.
    pub entry: u32,
    pub distance: u32,
    pub margin: u32,
    pub printing: Pick,
    /// Found where the last frame's card was, without looking for it.
    pub tracked: bool,
}

/// Which printing it is, as far as the frame says and no further.
#[derive(Debug, PartialEq, Eq)]
pub enum Pick {
    One(Printing),
    /// One set, but more than one collector number in it with this image.
    InSet {
        set: u16,
        printings: Vec<Printing>,
    },
    /// Printings in several sets share this image, and no remembered set is
    /// among them: the caller must ask, not guess.
    Undecided(Vec<Printing>),
}

impl Scanner {
    pub fn new(index: Index) -> Self {
        Self {
            index,
            tracked: None,
        }
    }

    pub fn index(&self) -> &Index {
        &self.index
    }

    /// Start a new feed: the next frame looks for a card rather than at where
    /// the last one was.
    pub fn forget(&mut self) {
        self.tracked = None;
    }

    /// `remembered_set` is the set the last card counted came from: a stack of
    /// cards being scanned is usually one set, so among printings the frame
    /// cannot tell apart, that set's is the one.
    pub fn scan(&mut self, frame: Frame, remembered_set: Option<&str>) -> Answer {
        let pyramid = Pyramid::of(frame);
        if let Some(quad) = self.tracked {
            let nearest = self.look_up(&pyramid, &quad);
            if let Some(n) = nearest
                .filter(|n| n.best.distance <= TRACKED_DISTANCE && n.margin() >= TRACKED_MARGIN)
            {
                return Answer::Card(self.card(&pyramid, quad, n, remembered_set, true));
            }
        }
        self.tracked = None;

        let mut found: Vec<(Quad, Nearest)> = detect(frame)
            .into_iter()
            .flat_map(upright)
            .filter_map(|q| Some((q, self.look_up(&pyramid, &q)?)))
            .collect();
        found.sort_by_key(|(_, n)| n.best.distance);
        let accepted = |n: &Nearest| n.best.distance <= DISTANCE && n.margin() >= MARGIN;
        if !found.first().is_some_and(|(_, n)| accepted(n)) {
            let refined: Vec<(Quad, Nearest)> = found
                .iter()
                .take(REFINED)
                .filter(|(_, n)| n.best.distance <= REFINE_FROM)
                .filter_map(|(q, _)| {
                    let q = self.refine(&pyramid, *q);
                    Some((q, self.look_up(&pyramid, &q)?))
                })
                .collect();
            found.extend(refined);
            found.sort_by_key(|(_, n)| (!accepted(n), n.best.distance));
        }
        match found.into_iter().next() {
            None => Answer::Nothing,
            Some((quad, n)) if n.best.distance <= DISTANCE && n.margin() >= MARGIN => {
                self.tracked = Some(quad);
                Answer::Card(self.card(&pyramid, quad, n, remembered_set, false))
            }
            Some((quad, nearest)) => Answer::Unsure { quad, nearest },
        }
    }

    /// `quad` moved side by side to where it hashes nearest the cards it is
    /// already nearest.
    fn refine(&self, pyramid: &Pyramid, quad: Quad) -> Quad {
        let targets: Vec<_> = self
            .index
            .nearest_k(&hash(pyramid, &quad), TARGETS)
            .into_iter()
            .map(|n| self.index.hash_of(n.entry))
            .collect();
        let cost = |q: &Quad| {
            let h = hash(pyramid, q);
            targets
                .iter()
                .map(|t| t.distance(&h))
                .min()
                .unwrap_or(u32::MAX)
        };
        let mut best = (cost(&quad), quad);
        let mut scale = 1.0;
        for _ in 0..NUDGE_PASSES {
            for side in 0..4 {
                let start = best.1;
                for nudge in NUDGES {
                    let q = start.nudged(side, nudge * scale);
                    let c = cost(&q);
                    if c < best.0 {
                        best = (c, q);
                    }
                }
            }
            scale /= 2.0;
        }
        best.1
    }

    fn look_up(&self, pyramid: &Pyramid, quad: &Quad) -> Option<Nearest> {
        self.index.nearest(&hash(pyramid, quad))
    }

    fn card(
        &self,
        pyramid: &Pyramid,
        quad: Quad,
        n: Nearest,
        remembered_set: Option<&str>,
        tracked: bool,
    ) -> Card {
        let h = hash(pyramid, &quad);
        let index = &self.index;
        let best_arts: Vec<u32> = index
            .printings_of(n.best.entry)
            .iter()
            .map(|p| p.art)
            .collect();
        // Every printing of the painting matched, and of any other this close,
        // nearest first.
        let mut alike: Vec<(u32, &Printing)> = index
            .same_card(n.best.entry)
            .map(|e| (index.hash_of(e).distance(&h), e))
            .flat_map(|(d, e)| index.printings_of(e).iter().map(move |p| (d, p)))
            .filter(|(d, p)| best_arts.contains(&p.art) || *d <= n.best.distance + OTHER_ART_SLACK)
            .collect();
        alike.sort_by_key(|(d, _)| *d);
        if let Some(set) = remembered_set {
            if alike.iter().any(|(_, p)| index.set(p) == set) {
                alike.retain(|(_, p)| index.set(p) == set);
            }
        }
        let decisive = match alike.as_slice() {
            [_] => true,
            [(first, _), (second, _), ..] => first + DECISIVE <= *second,
            [] => unreachable!("the best entry's own printings are alike"),
        };
        let first_set = alike[0].1.set;
        let printing = if decisive {
            Pick::One(alike[0].1.clone())
        } else if alike.iter().all(|(_, p)| p.set == first_set) {
            Pick::InSet {
                set: first_set,
                printings: alike.into_iter().map(|(_, p)| p.clone()).collect(),
            }
        } else {
            Pick::Undecided(alike.into_iter().map(|(_, p)| p.clone()).collect())
        };
        Card {
            quad,
            entry: n.best.entry,
            distance: n.best.distance,
            margin: n.margin(),
            printing,
            tracked,
        }
    }
}

/// The two ways up a found outline can be: its long sides are the card's
/// sides, so the card is upright or upside down, or sideways either way.
fn upright(quad: Quad) -> [Quad; 2] {
    let [top, right, ..] = quad.sides();
    if top > right {
        [quad.turned(3), quad.turned(1)]
    } else {
        [quad, quad.turned(2)]
    }
}
