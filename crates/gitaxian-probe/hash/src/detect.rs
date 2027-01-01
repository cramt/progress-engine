//! Finding a card's outline in a frame: the strongest straight edges, and the
//! four of them that make the most card-shaped quadrilateral.
//!
//! On a frame shrunk to at most `WORK_SIDE` pixels: edges by Sobel on whichever
//! colour channel changes most (a black border on a dark table differs in hue
//! more than in brightness), lines by a Hough transform restricted to roughly
//! horizontal and roughly vertical ones, then every pair of each scored as a
//! card. The card is assumed within 25° of upright or of sideways, as it is
//! when someone holds a camera over it.

use crate::geom::{Point, Quad};
use crate::image::Frame;

const WORK_SIDE: usize = 320;
/// A card's short side over its long: 63 mm by 88 mm.
pub(crate) const CARD_ASPECT: f32 = 63.0 / 88.0;
/// How far off horizontal or vertical a line may lean, in degrees.
const LEAN: i32 = 25;
/// How far from its own gradient's direction an edge pixel votes.
const VOTE_SPREAD: i32 = 3;
const PEAKS: usize = 40;

#[derive(Clone, Copy, Debug)]
struct Line {
    /// Of the line's normal, in whole degrees on 0..180.
    theta: i32,
    rho: f32,
    votes: f32,
}

struct Edges {
    width: usize,
    height: usize,
    /// Per pixel: the strongest channel's gradient.
    gx: Vec<f32>,
    gy: Vec<f32>,
    magnitude: Vec<f32>,
}

/// The likeliest card outlines in the frame, likeliest first, in frame pixels,
/// with the corners in order round the quad but not yet knowing which is the
/// card's top.
pub fn detect(frame: Frame) -> Vec<Quad> {
    let (small, scale) = shrink(frame);
    let edges = sobel(&blur(&small));
    let mut sorted: Vec<f32> = edges.magnitude.clone();
    sorted.sort_by(f32::total_cmp);
    let percentile = |p: f32| sorted[((sorted.len() - 1) as f32 * p) as usize];
    let vote_threshold = percentile(0.85).max(8.0);
    let support_threshold = percentile(0.80).max(6.0);

    let lines = hough(&edges, vote_threshold);
    let (horizontal, vertical): (Vec<Line>, Vec<Line>) = lines
        .into_iter()
        .partition(|l| (l.theta - 90).abs() <= LEAN);
    let horizontal = shortlist(horizontal);
    let vertical = shortlist(vertical);

    let (w, h) = (edges.width as f32, edges.height as f32);
    let mut scored: Vec<(f32, f32, Quad)> = Vec::new();
    for (i, a) in horizontal.iter().enumerate() {
        for b in &horizontal[i + 1..] {
            for (j, c) in vertical.iter().enumerate() {
                for d in &vertical[j + 1..] {
                    let Some(quad) = outline([*a, *b], [*c, *d]) else {
                        continue;
                    };
                    let Some(shape) = card_shape(&quad, w, h) else {
                        continue;
                    };
                    let support = quad
                        .sides_between()
                        .map(|(p, q)| support(&edges, p, q, support_threshold));
                    let min = support.iter().copied().fold(1.0, f32::min);
                    if min < 0.35 {
                        continue;
                    }
                    let mean = support.iter().sum::<f32>() / 4.0;
                    let area = quad.area() / (w * h);
                    scored.push((mean * min.sqrt() * shape * area * area, shape, quad));
                }
            }
        }
    }

    let mut picked: Vec<Quad> = Vec::new();
    let take = |quad: Quad, picked: &mut Vec<Quad>| {
        let near = 0.02 * w.max(h);
        let duplicate = picked.iter().any(|p| {
            p.0.iter()
                .zip(quad.0.iter())
                .all(|(a, b)| a.distance(*b) < near)
        });
        if !duplicate {
            picked.push(quad);
        }
    };
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, _, q) in scored.iter().take(3) {
        take(*q, &mut picked);
    }
    scored.sort_by(|a, b| b.1.total_cmp(&a.1));
    for (_, _, q) in scored.iter().take(2) {
        take(*q, &mut picked);
    }
    picked
        .into_iter()
        .map(|q| Quad(q.0.map(|p| Point::new(p.x / scale, p.y / scale))))
        .collect()
}

/// The quad's sides as corner pairs.
trait Sides {
    fn sides_between(&self) -> [(Point, Point); 4];
}

impl Sides for Quad {
    fn sides_between(&self) -> [(Point, Point); 4] {
        let c = self.0;
        std::array::from_fn(|i| (c[i], c[(i + 1) % 4]))
    }
}

/// Three RGB planes, box-averaged down to at most `WORK_SIDE`, and the scale
/// from frame pixels to theirs.
struct Planes {
    width: usize,
    height: usize,
    channels: [Vec<f32>; 3],
}

fn shrink(frame: Frame) -> (Planes, f32) {
    let factor = frame.width().max(frame.height()).div_ceil(WORK_SIDE).max(1);
    let (width, height) = (frame.width() / factor, frame.height() / factor);
    let rgba = frame.rgba();
    let mut channels: [Vec<f32>; 3] = std::array::from_fn(|_| vec![0.0; width * height]);
    let n = (factor * factor) as f32;
    for y in 0..height {
        for x in 0..width {
            let mut sum = [0u32; 3];
            for sy in y * factor..(y + 1) * factor {
                let row = sy * frame.width();
                for sx in x * factor..(x + 1) * factor {
                    let p = (row + sx) * 4;
                    for (c, s) in sum.iter_mut().enumerate() {
                        *s += u32::from(rgba[p + c]);
                    }
                }
            }
            for c in 0..3 {
                channels[c][y * width + x] = sum[c] as f32 / n;
            }
        }
    }
    (
        Planes {
            width,
            height,
            channels,
        },
        1.0 / factor as f32,
    )
}

/// 3x3 binomial, so single-pixel noise and texture do not read as edges.
fn blur(p: &Planes) -> Planes {
    let (w, h) = (p.width, p.height);
    let at = |c: &Vec<f32>, x: isize, y: isize| {
        c[(y.clamp(0, h as isize - 1) as usize) * w + x.clamp(0, w as isize - 1) as usize]
    };
    let channels = p.channels.each_ref().map(|c| {
        let mut out = vec![0.0; w * h];
        for y in 0..h as isize {
            for x in 0..w as isize {
                let mut s = 0.0;
                for (dy, wy) in [(-1, 1.0), (0, 2.0), (1, 1.0)] {
                    for (dx, wx) in [(-1, 1.0), (0, 2.0), (1, 1.0)] {
                        s += wy * wx * at(c, x + dx, y + dy);
                    }
                }
                out[y as usize * w + x as usize] = s / 16.0;
            }
        }
        out
    });
    Planes {
        width: w,
        height: h,
        channels,
    }
}

fn sobel(p: &Planes) -> Edges {
    let (w, h) = (p.width, p.height);
    let mut edges = Edges {
        width: w,
        height: h,
        gx: vec![0.0; w * h],
        gy: vec![0.0; w * h],
        magnitude: vec![0.0; w * h],
    };
    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            let i = y * w + x;
            for c in &p.channels {
                let v = |dx: isize, dy: isize| {
                    c[((y as isize + dy) as usize) * w + (x as isize + dx) as usize]
                };
                let gx = v(1, -1) + 2.0 * v(1, 0) + v(1, 1) - v(-1, -1) - 2.0 * v(-1, 0) - v(-1, 1);
                let gy = v(-1, 1) + 2.0 * v(0, 1) + v(1, 1) - v(-1, -1) - 2.0 * v(0, -1) - v(1, -1);
                let m = gx.hypot(gy);
                if m > edges.magnitude[i] {
                    edges.magnitude[i] = m;
                    edges.gx[i] = gx;
                    edges.gy[i] = gy;
                }
            }
        }
    }
    edges
}

/// Lines as (normal angle, distance from the origin), each edge pixel voting
/// only near its own gradient's angle, so texture at every angle adds little.
fn hough(edges: &Edges, threshold: f32) -> Vec<Line> {
    let (w, h) = (edges.width, edges.height);
    let max_rho = ((w * w + h * h) as f32).sqrt().ceil() as i32;
    let rhos = (2 * max_rho + 1) as usize;
    let mut acc = vec![0f32; 180 * rhos];
    let trig: Vec<(f32, f32)> = (0..180)
        .map(|t| (t as f32).to_radians())
        .map(|a| (a.cos(), a.sin()))
        .collect();
    let allowed = |t: i32| (t - 90).abs() <= LEAN || t <= LEAN || t >= 180 - LEAN;
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let m = edges.magnitude[i];
            if m < threshold {
                continue;
            }
            let weight = m.min(4.0 * threshold);
            let angle = edges.gy[i]
                .atan2(edges.gx[i])
                .to_degrees()
                .rem_euclid(180.0)
                .round() as i32;
            for d in -VOTE_SPREAD..=VOTE_SPREAD {
                let t = (angle + d).rem_euclid(180);
                if !allowed(t) {
                    continue;
                }
                let (c, s) = trig[t as usize];
                let rho = (x as f32 * c + y as f32 * s).round() as i32 + max_rho;
                acc[t as usize * rhos + rho as usize] += weight;
            }
        }
    }

    // Peaks: the most voted cell within 3° and 2 px of itself, the angle
    // wrapping round with rho's sign flipped.
    let cell = |t: i32, r: i32| -> f32 {
        let (t, r) = if t < 0 {
            (t + 180, 2 * max_rho - r)
        } else if t >= 180 {
            (t - 180, 2 * max_rho - r)
        } else {
            (t, r)
        };
        if r < 0 || r as usize >= rhos {
            0.0
        } else {
            acc[t as usize * rhos + r as usize]
        }
    };
    let mut peaks = Vec::new();
    for t in 0..180i32 {
        if !allowed(t) {
            continue;
        }
        for r in 0..rhos as i32 {
            let v = acc[t as usize * rhos + r as usize];
            if v <= 0.0 {
                continue;
            }
            let is_peak = (-3..=3).all(|dt| {
                (-2..=2).all(|dr| {
                    (dt == 0 && dr == 0) || {
                        let o = cell(t + dt, r + dr);
                        // Ties go to the earlier cell, so a plateau keeps one.
                        o < v || (o == v && (dt, dr) > (0, 0))
                    }
                })
            });
            if is_peak {
                peaks.push(Line {
                    theta: t,
                    rho: (r - max_rho) as f32,
                    votes: v,
                });
            }
        }
    }
    peaks.sort_by(|a, b| b.votes.total_cmp(&a.votes));
    peaks.truncate(PEAKS);
    peaks
}

/// The lines worth pairing: the ten strongest, and the four outermost and four
/// innermost, since a card's edge is often not among the strongest lines in a
/// busy frame but is at the outside of the ones the card's own frame makes.
fn shortlist(mut lines: Vec<Line>) -> Vec<Line> {
    let Some(top) = lines.iter().map(|l| l.votes).reduce(f32::max) else {
        return lines;
    };
    lines.retain(|l| l.votes >= 0.12 * top);
    lines.sort_by(|a, b| b.votes.total_cmp(&a.votes));
    let mut out: Vec<Line> = lines.iter().take(10).copied().collect();
    let mut by_position = lines.clone();
    by_position.sort_by(|a, b| position(a).total_cmp(&position(b)));
    let n = by_position.len();
    for l in by_position[..n.min(4)]
        .iter()
        .chain(&by_position[n.saturating_sub(4)..])
    {
        if !out.iter().any(|o| o.theta == l.theta && o.rho == l.rho) {
            out.push(*l);
        }
    }
    out
}

/// Signed distance from the origin along the normal, with a vertical line's
/// normal near 180° folded back to near 0°, so lines sort left to right and
/// top to bottom.
fn position(l: &Line) -> f32 {
    if l.theta > 90 + LEAN {
        -l.rho
    } else {
        l.rho
    }
}

fn intersect(a: Line, b: Line) -> Option<Point> {
    let (ta, tb) = ((a.theta as f32).to_radians(), (b.theta as f32).to_radians());
    let (ca, sa, cb, sb) = (ta.cos(), ta.sin(), tb.cos(), tb.sin());
    let det = ca * sb - sa * cb;
    if det.abs() < 1e-6 {
        return None;
    }
    Some(Point::new(
        (a.rho * sb - b.rho * sa) / det,
        (b.rho * ca - a.rho * cb) / det,
    ))
}

/// Corners clockwise from top left, the horizontals sorted top first and the
/// verticals left first.
fn outline(mut horizontal: [Line; 2], mut vertical: [Line; 2]) -> Option<Quad> {
    horizontal.sort_by(|a, b| position(a).total_cmp(&position(b)));
    vertical.sort_by(|a, b| position(a).total_cmp(&position(b)));
    let [top, bottom] = horizontal;
    let [left, right] = vertical;
    Some(Quad([
        intersect(top, left)?,
        intersect(top, right)?,
        intersect(bottom, right)?,
        intersect(bottom, left)?,
    ]))
}

/// How card-shaped the quad is, 0-1, or `None` when it is not a card at all:
/// off the frame, the wrong proportions, too small, or too far from a rectangle.
fn card_shape(quad: &Quad, w: f32, h: f32) -> Option<f32> {
    let slack = 0.08;
    let inside = quad.0.iter().all(|p| {
        p.x >= -slack * w
            && p.x <= (1.0 + slack) * w
            && p.y >= -slack * h
            && p.y <= (1.0 + slack) * h
    });
    if !inside {
        return None;
    }
    let [a, b, c, d] = quad.sides();
    if a.min(c) < 0.8 * a.max(c) || b.min(d) < 0.8 * b.max(d) {
        return None;
    }
    let (across, along) = ((a + c) / 2.0, (b + d) / 2.0);
    let aspect = across.min(along) / across.max(along);
    if !(0.6..=0.84).contains(&aspect) || quad.area() < 0.03 * w * h {
        return None;
    }
    Some(1.0 - 2.0 * (aspect - CARD_ASPECT).abs())
}

/// The share of points along a side with an edge pixel in the 3x3 around them.
fn support(edges: &Edges, p: Point, q: Point, threshold: f32) -> f32 {
    let steps = (p.distance(q) / 2.0).ceil().max(8.0) as usize;
    let (w, h) = (edges.width as isize, edges.height as isize);
    let mut hits = 0;
    for s in 0..steps {
        let f = (s as f32 + 0.5) / steps as f32;
        let (x, y) = (
            (p.x + (q.x - p.x) * f).round() as isize,
            (p.y + (q.y - p.y) * f).round() as isize,
        );
        let hit = (-1..=1).any(|dy| {
            (-1..=1).any(|dx| {
                let (x, y) = (x + dx, y + dy);
                x >= 0
                    && y >= 0
                    && x < w
                    && y < h
                    && edges.magnitude[(y * w + x) as usize] >= threshold
            })
        });
        hits += usize::from(hit);
    }
    hits as f32 / steps as f32
}
