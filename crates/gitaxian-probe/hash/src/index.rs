//! Every printing's hash, and the lookup from a frame's hash to the nearest.
//!
//! The file is built natively from Scryfall's images and read in the browser,
//! both through [`Index`], so the format lives in this one module. All
//! integers are little-endian:
//!
//! ```text
//! b"GPHI"  u32 version  u64 built (unix seconds)
//! u32 names   then that many bytes: card names joined by '\n', sorted
//! u32 sets    then that many bytes: set codes joined by '\n'
//! u32 entries then per entry: [u64; 4] hash, u32 name, u32 printings
//! u32 printings then per printing: [u8; 16] scryfall id, u16 set, u32 art,
//!              u8 length, that many bytes of collector number
//! ```
//!
//! An entry is one distinct hash of one card, its printings the ones whose
//! image hashed to it. Entries are grouped by name, in name order, so a card's
//! entries are one run and the printing can be settled among them.

use crate::phash::Hash;
use std::ops::Range;

const MAGIC: &[u8; 4] = b"GPHI";
const VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Printing {
    pub scryfall_id: [u8; 16],
    pub set: u16,
    /// Printings with one painting share this: Scryfall's `illustration_id`,
    /// numbered by the builder. What a frame cannot tell apart.
    pub art: u32,
    pub number: String,
}

pub struct Index {
    built: u64,
    names: Vec<String>,
    sets: Vec<String>,
    hashes: Vec<Hash>,
    entry_name: Vec<u32>,
    /// Entry i's printings are `printings[starts[i]..starts[i + 1]]`.
    starts: Vec<u32>,
    printings: Vec<Printing>,
    /// Name i's entries are `by_name[i]..by_name[i + 1]`.
    by_name: Vec<u32>,
}

/// One printing's image, as the builder hands it in.
pub struct Image {
    pub name: String,
    pub hash: Hash,
    pub printing: Printing,
}

#[derive(Debug, PartialEq, Eq)]
pub enum IndexError {
    NotAnIndex,
    Version(u32),
    Truncated,
    Corrupt(&'static str),
}

impl std::fmt::Display for IndexError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            IndexError::NotAnIndex => write!(f, "not a card hash index"),
            IndexError::Version(v) => write!(f, "index version {v}, this reads {VERSION}"),
            IndexError::Truncated => write!(f, "the index ends early"),
            IndexError::Corrupt(what) => write!(f, "the index is corrupt: {what}"),
        }
    }
}

impl std::error::Error for IndexError {}

/// One entry and how far it is from the hash looked up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Near {
    pub entry: u32,
    pub distance: u32,
}

/// What a lookup found: the nearest entry, and the nearest of any other card,
/// the gap between the two being how sure the match is.
#[derive(Clone, Copy, Debug)]
pub struct Nearest {
    pub best: Near,
    pub runner_up: Option<Near>,
}

impl Nearest {
    /// How many bits nearer the best is than any other card. As wide as a hash
    /// when the index holds one card.
    pub fn margin(&self) -> u32 {
        self.runner_up
            .map_or(256, |r| r.distance - self.best.distance)
    }
}

impl Index {
    /// `sets` are the set codes `Printing::set` indexes.
    pub fn build(built: u64, sets: Vec<String>, mut images: Vec<Image>) -> Index {
        images.sort_by(|a, b| a.name.cmp(&b.name).then(a.hash.0.cmp(&b.hash.0)));
        let mut index = Index {
            built,
            names: Vec::new(),
            sets,
            hashes: Vec::new(),
            entry_name: Vec::new(),
            starts: vec![0],
            printings: Vec::new(),
            by_name: Vec::new(),
        };
        for image in images {
            if index.names.last() != Some(&image.name) {
                index.names.push(image.name);
                index.by_name.push(index.hashes.len() as u32);
            }
            let name = index.names.len() as u32 - 1;
            let same_entry =
                index.hashes.last() == Some(&image.hash) && index.entry_name.last() == Some(&name);
            if !same_entry {
                index.hashes.push(image.hash);
                index.entry_name.push(name);
                index.starts.push(index.printings.len() as u32);
            }
            index.printings.push(image.printing);
            *index.starts.last_mut().expect("starts holds 0") = index.printings.len() as u32;
        }
        index.by_name.push(index.hashes.len() as u32);
        index
    }

    pub fn built(&self) -> u64 {
        self.built
    }

    pub fn entries(&self) -> usize {
        self.hashes.len()
    }

    pub fn printing_count(&self) -> usize {
        self.printings.len()
    }

    pub fn name_count(&self) -> usize {
        self.names.len()
    }

    pub fn name_of(&self, entry: u32) -> &str {
        &self.names[self.entry_name[entry as usize] as usize]
    }

    pub fn set(&self, printing: &Printing) -> &str {
        self.set_name(printing.set)
    }

    /// The set code `Printing::set` numbers.
    pub fn set_name(&self, set: u16) -> &str {
        &self.sets[set as usize]
    }

    pub fn hash_of(&self, entry: u32) -> Hash {
        self.hashes[entry as usize]
    }

    pub fn printings_of(&self, entry: u32) -> &[Printing] {
        let e = entry as usize;
        &self.printings[self.starts[e] as usize..self.starts[e + 1] as usize]
    }

    /// Every entry of the card `entry` is of, itself included.
    pub fn same_card(&self, entry: u32) -> Range<u32> {
        let name = self.entry_name[entry as usize] as usize;
        self.by_name[name]..self.by_name[name + 1]
    }

    /// The `k` entries nearest `hash`, nearest first.
    pub fn nearest_k(&self, hash: &Hash, k: usize) -> Vec<Near> {
        let mut out: Vec<Near> = Vec::with_capacity(k + 1);
        for (i, h) in self.hashes.iter().enumerate() {
            let distance = h.distance(hash);
            if out.len() == k && out.last().is_some_and(|l| l.distance <= distance) {
                continue;
            }
            let at = out.partition_point(|n| n.distance <= distance);
            out.insert(
                at,
                Near {
                    entry: i as u32,
                    distance,
                },
            );
            out.truncate(k);
        }
        out
    }

    /// `None` only for an empty index.
    pub fn nearest(&self, hash: &Hash) -> Option<Nearest> {
        let mut best: Option<Near> = None;
        let mut runner_up: Option<Near> = None;
        for (i, h) in self.hashes.iter().enumerate() {
            let near = Near {
                entry: i as u32,
                distance: h.distance(hash),
            };
            match best {
                None => best = Some(near),
                Some(b) if near.distance < b.distance => {
                    if self.entry_name[i] != self.entry_name[b.entry as usize] {
                        runner_up = Some(b);
                    }
                    best = Some(near);
                }
                Some(b) => {
                    let other = self.entry_name[i] != self.entry_name[b.entry as usize];
                    if other && runner_up.is_none_or(|r| near.distance < r.distance) {
                        runner_up = Some(near);
                    }
                }
            }
        }
        best.map(|best| Nearest { best, runner_up })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&self.built.to_le_bytes());
        for block in [&self.names, &self.sets] {
            let joined = block.join("\n");
            out.extend_from_slice(&(joined.len() as u32).to_le_bytes());
            out.extend_from_slice(joined.as_bytes());
        }
        out.extend_from_slice(&(self.hashes.len() as u32).to_le_bytes());
        for (i, h) in self.hashes.iter().enumerate() {
            for w in h.0 {
                out.extend_from_slice(&w.to_le_bytes());
            }
            out.extend_from_slice(&self.entry_name[i].to_le_bytes());
            out.extend_from_slice(&(self.starts[i + 1] - self.starts[i]).to_le_bytes());
        }
        out.extend_from_slice(&(self.printings.len() as u32).to_le_bytes());
        for p in &self.printings {
            out.extend_from_slice(&p.scryfall_id);
            out.extend_from_slice(&p.set.to_le_bytes());
            out.extend_from_slice(&p.art.to_le_bytes());
            out.push(p.number.len() as u8);
            out.extend_from_slice(p.number.as_bytes());
        }
        out
    }

    pub fn parse(bytes: &[u8]) -> Result<Index, IndexError> {
        let mut r = Reader { bytes, at: 0 };
        if r.take(4)? != MAGIC {
            return Err(IndexError::NotAnIndex);
        }
        let version = r.u32()?;
        if version != VERSION {
            return Err(IndexError::Version(version));
        }
        let built = r.u64()?;
        let lines = |r: &mut Reader| -> Result<Vec<String>, IndexError> {
            let len = r.u32()? as usize;
            let text = std::str::from_utf8(r.take(len)?)
                .map_err(|_| IndexError::Corrupt("a name or set code is not UTF-8"))?;
            Ok(if text.is_empty() {
                Vec::new()
            } else {
                text.split('\n').map(str::to_owned).collect()
            })
        };
        let names = lines(&mut r)?;
        let sets = lines(&mut r)?;

        let entries = r.u32()? as usize;
        let mut hashes = Vec::with_capacity(entries);
        let mut entry_name = Vec::with_capacity(entries);
        let mut starts = Vec::with_capacity(entries + 1);
        starts.push(0u32);
        let mut by_name = Vec::with_capacity(names.len() + 1);
        for i in 0..entries {
            hashes.push(Hash([r.u64()?, r.u64()?, r.u64()?, r.u64()?]));
            let name = r.u32()?;
            let count = r.u32()?;
            if name as usize >= names.len() {
                return Err(IndexError::Corrupt("an entry names no card"));
            }
            match entry_name.last() {
                Some(&last) if name < last => {
                    return Err(IndexError::Corrupt("entries are not grouped by name"))
                }
                Some(&last) if name == last => {}
                _ => {
                    if name as usize != by_name.len() {
                        return Err(IndexError::Corrupt("a card has no entries"));
                    }
                    by_name.push(i as u32);
                }
            }
            entry_name.push(name);
            starts.push(starts[i] + count);
        }
        by_name.push(entries as u32);
        if by_name.len() != names.len() + 1 {
            return Err(IndexError::Corrupt("a card has no entries"));
        }

        let count = r.u32()? as usize;
        if starts.last() != Some(&(count as u32)) {
            return Err(IndexError::Corrupt("entries and printings disagree"));
        }
        let mut printings = Vec::with_capacity(count);
        for _ in 0..count {
            let scryfall_id = r.take(16)?.try_into().expect("took 16");
            let set = u16::from_le_bytes(r.take(2)?.try_into().expect("took 2"));
            if set as usize >= sets.len() {
                return Err(IndexError::Corrupt("a printing names no set"));
            }
            let art = r.u32()?;
            let len = r.take(1)?[0] as usize;
            let number = std::str::from_utf8(r.take(len)?)
                .map_err(|_| IndexError::Corrupt("a collector number is not UTF-8"))?
                .to_owned();
            printings.push(Printing {
                scryfall_id,
                set,
                art,
                number,
            });
        }
        if r.at != bytes.len() {
            return Err(IndexError::Corrupt("bytes after the last printing"));
        }
        Ok(Index {
            built,
            names,
            sets,
            hashes,
            entry_name,
            starts,
            printings,
            by_name,
        })
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], IndexError> {
        let end = self.at.checked_add(n).ok_or(IndexError::Truncated)?;
        let got = self.bytes.get(self.at..end).ok_or(IndexError::Truncated)?;
        self.at = end;
        Ok(got)
    }

    fn u32(&mut self) -> Result<u32, IndexError> {
        Ok(u32::from_le_bytes(
            self.take(4)?.try_into().expect("took 4"),
        ))
    }

    fn u64(&mut self) -> Result<u64, IndexError> {
        Ok(u64::from_le_bytes(
            self.take(8)?.try_into().expect("took 8"),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(name: &str, bits: u64, set: u16, number: &str) -> Image {
        Image {
            name: name.into(),
            hash: Hash([bits, 0, 0, 0]),
            printing: Printing {
                scryfall_id: [set as u8; 16],
                set,
                art: 0,
                number: number.into(),
            },
        }
    }

    fn sample() -> Index {
        Index::build(
            7,
            vec!["lea".into(), "leb".into()],
            vec![
                image("Shock", 0b1111_0000, 0, "1"),
                image("Black Lotus", 0b1, 0, "232"),
                // A reprint whose image hashed the same: one entry, two printings.
                image("Black Lotus", 0b1, 1, "233"),
                image("Black Lotus", 0b11, 1, "234"),
            ],
        )
    }

    #[test]
    fn it_reads_back_what_it_wrote() {
        let index = sample();
        let back = Index::parse(&index.to_bytes()).unwrap();
        assert_eq!(back.to_bytes(), index.to_bytes());
        assert_eq!(
            (back.name_count(), back.entries(), back.printing_count()),
            (2, 3, 4)
        );
        assert_eq!(back.printings_of(0).len(), 2);
        assert_eq!(back.same_card(1), 0..2);
        assert_eq!(back.name_of(2), "Shock");
    }

    #[test]
    fn the_runner_up_is_always_another_card() {
        let index = sample();
        let found = index.nearest(&Hash([0b1, 0, 0, 0])).unwrap();
        assert_eq!((found.best.entry, found.best.distance), (0, 0));
        let r = found.runner_up.unwrap();
        assert_eq!(index.name_of(r.entry), "Shock");
        assert_eq!(found.margin(), 5);
    }

    #[test]
    fn a_cut_short_index_is_refused() {
        let bytes = sample().to_bytes();
        for cut in [3, 20, bytes.len() - 1] {
            assert!(Index::parse(&bytes[..cut]).is_err(), "cut at {cut}");
        }
    }
}
