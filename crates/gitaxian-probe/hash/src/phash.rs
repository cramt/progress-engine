//! The hash: the whole card's grey image, flattened out of the frame, reduced
//! to which of its coarse frequencies are above their median.
//!
//! Whole card, not just the art, because the frame and the text are what tell
//! two printings with one painting apart, and a card's name is in it too.

use crate::geom::Quad;
use crate::image::Pyramid;
use std::sync::OnceLock;

/// The grid the card is sampled on, and the corner of its DCT that is kept.
const SIDE: usize = 64;
const LOW: usize = 16;

/// Inside the border, where a sleeve's edge, the table and a rounded corner
/// are not.
const INSET_X: (f32, f32) = (0.05, 0.95);
const INSET_Y: (f32, f32) = (0.04, 0.96);

/// How many pixels the card's long side should span where it is sampled: as
/// near to the grid's own resolution as the pyramid allows, so that a scan and
/// a camera frame are both read off a card of about that size.
const SAMPLED_LONG_SIDE: f32 = 192.0;

/// 256 bits, one per kept coefficient, row by row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Hash(pub [u64; 4]);

impl Hash {
    pub fn distance(&self, other: &Hash) -> u32 {
        self.0
            .iter()
            .zip(other.0)
            .map(|(a, b)| (a ^ b).count_ones())
            .sum()
    }
}

/// The card `quad` outlines in the frame `pyramid` was made of.
pub fn hash(pyramid: &Pyramid, quad: &Quad) -> Hash {
    let long = quad.sides().into_iter().fold(0.0, f32::max);
    let (luma, scale) = pyramid.level_for(long, SAMPLED_LONG_SIDE);
    let projection = quad.projection();

    // Each grid cell is the mean of four bilinear samples inside it.
    let mut grid = [0f32; SIDE * SIDE];
    let (du, dv) = (INSET_X.1 - INSET_X.0, INSET_Y.1 - INSET_Y.0);
    for row in 0..SIDE {
        for col in 0..SIDE {
            let mut sum = 0.0;
            for (su, sv) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                let u = INSET_X.0 + du * (col as f32 + su) / SIDE as f32;
                let v = INSET_Y.0 + dv * (row as f32 + sv) / SIDE as f32;
                let p = projection.map(u, v);
                sum += luma.sample(p.x * scale, p.y * scale);
            }
            grid[row * SIDE + col] = sum / 4.0;
        }
    }
    bits(&low_frequencies(&grid))
}

/// DCT-II of the grid, the top-left `LOW`x`LOW` of it, done as `C X Cᵀ`.
fn low_frequencies(grid: &[f32; SIDE * SIDE]) -> [f32; LOW * LOW] {
    let c = cosines();
    // First along rows: `half[k][col]` is coefficient k of column `col`.
    let mut half = [0f32; LOW * SIDE];
    for k in 0..LOW {
        for col in 0..SIDE {
            half[k * SIDE + col] = (0..SIDE)
                .map(|row| c[k * SIDE + row] * grid[row * SIDE + col])
                .sum();
        }
    }
    let mut out = [0f32; LOW * LOW];
    for k in 0..LOW {
        for l in 0..LOW {
            out[k * LOW + l] = (0..SIDE)
                .map(|col| half[k * SIDE + col] * c[l * SIDE + col])
                .sum();
        }
    }
    out
}

fn cosines() -> &'static [f32; LOW * SIDE] {
    static TABLE: OnceLock<[f32; LOW * SIDE]> = OnceLock::new();
    TABLE.get_or_init(|| {
        std::array::from_fn(|i| {
            let (k, n) = ((i / SIDE) as f64, (i % SIDE) as f64);
            (std::f64::consts::PI * (2.0 * n + 1.0) * k / (2.0 * SIDE as f64)).cos() as f32
        })
    })
}

/// Each coefficient against the median of all but the DC term, which is the
/// card's overall brightness and would sit above any median.
fn bits(coefficients: &[f32; LOW * LOW]) -> Hash {
    let mut rest: Vec<f32> = coefficients[1..].to_vec();
    rest.sort_by(f32::total_cmp);
    let median = rest[rest.len() / 2];
    let mut words = [0u64; 4];
    for (i, c) in coefficients.iter().enumerate() {
        if *c > median {
            words[i / 64] |= 1 << (i % 64);
        }
    }
    Hash(words)
}
