//! The hash reader as a JavaScript API (ADR-0044): a frame in, the card it
//! holds out, in tens of milliseconds and with no model. Meant for a Web
//! Worker, since a frame's read is synchronous.

use facet::Facet;
use gitaxian_probe_hash::{Answer, Frame, Index, Pick, Printing, Quad, Scanner};
use wasm_bindgen::prelude::*;

/// What one frame held. `nothing` and `unsure` are where the slower reader,
/// Delver, may look.
// facet reads a variant's fields by reflection, which rustc does not count.
#[allow(dead_code)]
#[derive(Facet)]
#[facet(tag = "kind", rename_all = "snake_case")]
#[repr(u8)]
enum Read {
    Nothing,
    /// Card-shaped, but its hash is no card's or near two.
    Unsure {
        corners: Vec<f32>,
        nearest: String,
        distance: u32,
    },
    Card {
        name: String,
        corners: Vec<f32>,
        distance: u32,
        margin: u32,
        /// Found where the last frame's card was.
        tracked: bool,
        printing: Printings,
    },
}

/// Which printing the frame says it is, and no more.
#[allow(dead_code)]
#[derive(Facet)]
#[facet(tag = "kind", rename_all = "snake_case")]
#[repr(u8)]
enum Printings {
    One {
        printing: Wire,
    },
    /// One set, several collector numbers with this image.
    InSet {
        set: String,
        printings: Vec<Wire>,
    },
    /// Several sets share this image: ask, never guess. Nearest first.
    Undecided {
        printings: Vec<Wire>,
    },
}

#[derive(Facet)]
struct Wire {
    scryfall_id: String,
    set: String,
    number: String,
}

/// The index, loaded, and the outline carried from frame to frame.
#[wasm_bindgen]
pub struct HashReader {
    scanner: Scanner,
}

#[wasm_bindgen]
impl HashReader {
    /// Parse an index `probe-index` wrote.
    #[wasm_bindgen(constructor)]
    pub fn new(index: &[u8]) -> Result<HashReader, JsError> {
        let index = Index::parse(index).map_err(|e| JsError::new(&format!("the index: {e}")))?;
        Ok(HashReader {
            scanner: Scanner::new(index),
        })
    }

    /// How many printings it knows.
    #[wasm_bindgen(getter)]
    pub fn printings(&self) -> usize {
        self.scanner.index().printing_count()
    }

    /// When the index was built, in seconds since 1970.
    #[wasm_bindgen(getter)]
    pub fn built(&self) -> f64 {
        self.scanner.index().built() as f64
    }

    /// Start a new feed, so the next frame does not look where the last
    /// card was.
    pub fn forget(&mut self) {
        self.scanner.forget();
    }

    /// Read one RGBA frame. `remembered_set`, the set of the last card
    /// counted, settles printings the frame cannot tell apart. JSON: a `Read`.
    pub fn read(
        &mut self,
        rgba: &[u8],
        width: u32,
        height: u32,
        remembered_set: Option<String>,
    ) -> Result<String, JsError> {
        let frame = Frame::new(width as usize, height as usize, rgba)
            .ok_or_else(|| JsError::new("the frame is not width × height RGBA"))?;
        let read = match self.scanner.scan(frame, remembered_set.as_deref()) {
            Answer::Nothing => Read::Nothing,
            Answer::Unsure { quad, nearest } => Read::Unsure {
                corners: corners(&quad),
                nearest: self.scanner.index().name_of(nearest.best.entry).to_owned(),
                distance: nearest.best.distance,
            },
            Answer::Card(card) => {
                let index = self.scanner.index();
                let wire = |p: &Printing| Wire {
                    scryfall_id: uuid(&p.scryfall_id),
                    set: index.set(p).to_owned(),
                    number: p.number.clone(),
                };
                Read::Card {
                    name: index.name_of(card.entry).to_owned(),
                    corners: corners(&card.quad),
                    distance: card.distance,
                    margin: card.margin,
                    tracked: card.tracked,
                    printing: match &card.printing {
                        Pick::One(p) => Printings::One { printing: wire(p) },
                        Pick::InSet { set, printings } => Printings::InSet {
                            set: index.set_name(*set).to_owned(),
                            printings: printings.iter().map(wire).collect(),
                        },
                        Pick::Undecided(printings) => Printings::Undecided {
                            printings: printings.iter().map(wire).collect(),
                        },
                    },
                }
            }
        };
        facet_json::to_string(&read).map_err(|e| JsError::new(&format!("encoding the read: {e}")))
    }
}

/// `[x0, y0, … x3, y3]`: top left, top right, bottom right, bottom left of
/// the card itself.
fn corners(quad: &Quad) -> Vec<f32> {
    quad.0.iter().flat_map(|p| [p.x, p.y]).collect()
}

fn uuid(id: &[u8; 16]) -> String {
    let hex: String = id.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}
