//! Card scanning by perceptual hash, the way Moxfield's scanner does it: find
//! the card's outline in the frame, hash the card flattened out of it, and look
//! the hash up among every printing's. No model and no threads, so a frame of
//! a card already found costs a few milliseconds.

mod geom;
mod image;
mod phash;

pub use geom::{Point, Quad};
pub use image::{Frame, Luma, Pyramid};
pub use phash::{hash, Hash};
mod index;

pub use index::{Image, Index, IndexError, Near, Nearest, Printing};
mod detect;

pub use detect::detect;
mod scan;

pub use scan::{Answer, Card, Pick, Scanner};
