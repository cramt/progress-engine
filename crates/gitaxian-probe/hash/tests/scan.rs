//! The scanner on cards drawn here: no Scryfall images and no index file, so it
//! runs anywhere. Each card is blobs of colour from its own seed inside a black
//! border, which is enough to tell twenty of them apart and find their edges.
//! The bench (`examples/bench.rs`) is where real cards and the real index are.

use gitaxian_probe_hash::{
    detect, hash, Answer, Frame, Hash, Image, Index, Pick, Point, Printing, Pyramid, Quad, Scanner,
};

const CARD: (usize, usize) = (252, 352);
const TABLE: [u8; 4] = [70, 60, 55, 255];

fn rng(seed: u64) -> impl FnMut() -> f32 {
    let mut s = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    move || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s % 10_000) as f32 / 10_000.0
    }
}

/// Card `seed` as a scan: its own blobs inside a black border.
fn card(seed: u64) -> Vec<u8> {
    let (w, h) = CARD;
    let mut r = rng(seed);
    let blobs: Vec<(f32, f32, f32, [u8; 3])> = (0..14)
        .map(|_| {
            let c = [
                (r() * 255.0) as u8,
                (r() * 255.0) as u8,
                (r() * 255.0) as u8,
            ];
            (r() * w as f32, r() * h as f32, 20.0 + r() * 70.0, c)
        })
        .collect();
    let mut px = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let border = x < 12 || y < 12 || x >= w - 12 || y >= h - 12;
            let mut c = [235u8, 225, 200];
            if border {
                c = [12, 12, 12];
            } else {
                for (bx, by, br, bc) in &blobs {
                    if (x as f32 - bx).hypot(y as f32 - by) < *br {
                        c = *bc;
                    }
                }
            }
            px.extend_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    px
}

/// A 960x720 frame of the table with `scan` drawn where `quad` says.
fn framed(scan: &[u8], quad: Quad) -> Vec<u8> {
    let (fw, fh) = (960usize, 720usize);
    let (w, h) = CARD;
    // Inverse map by bilinear interpolation of the corners: near enough to a
    // projection for the small tilts used here.
    let [a, b, c, d] = quad.0;
    let mut out = Vec::with_capacity(fw * fh * 4);
    for y in 0..fh {
        for x in 0..fw {
            let p = Point::new(x as f32, y as f32);
            out.extend_from_slice(&match invert(p, a, b, c, d) {
                Some((u, v)) if (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v) => {
                    let (sx, sy) = ((u * w as f32) as usize, (v * h as f32) as usize);
                    let i = (sy * w + sx) * 4;
                    [scan[i], scan[i + 1], scan[i + 2], 255]
                }
                _ => TABLE,
            });
        }
    }
    out
}

/// (u, v) with the bilinear blend of the corners at p, by Newton's method.
fn invert(p: Point, a: Point, b: Point, c: Point, d: Point) -> Option<(f32, f32)> {
    let at = |u: f32, v: f32| {
        let top = (a.x + (b.x - a.x) * u, a.y + (b.y - a.y) * u);
        let bottom = (d.x + (c.x - d.x) * u, d.y + (c.y - d.y) * u);
        (
            top.0 + (bottom.0 - top.0) * v,
            top.1 + (bottom.1 - top.1) * v,
        )
    };
    let (mut u, mut v) = (0.5, 0.5);
    for _ in 0..12 {
        let (x, y) = at(u, v);
        let e = 1e-3;
        let (xu, yu) = at(u + e, v);
        let (xv, yv) = at(u, v + e);
        let (j11, j21, j12, j22) = ((xu - x) / e, (yu - y) / e, (xv - x) / e, (yv - y) / e);
        let det = j11 * j22 - j12 * j21;
        if det.abs() < 1e-9 {
            return None;
        }
        let (rx, ry) = (p.x - x, p.y - y);
        u += (j22 * rx - j12 * ry) / det;
        v += (j11 * ry - j21 * rx) / det;
    }
    Some((u, v))
}

fn upright(cx: f32, cy: f32, scale: f32, degrees: f32) -> Quad {
    let (w, h) = (CARD.0 as f32 * scale / 2.0, CARD.1 as f32 * scale / 2.0);
    let (s, c) = degrees.to_radians().sin_cos();
    Quad(
        [(-w, -h), (w, -h), (w, h), (-w, h)]
            .map(|(x, y)| Point::new(cx + x * c - y * s, cy + x * s + y * c)),
    )
}

fn scan_hash(seed: u64) -> Hash {
    let px = card(seed);
    let frame = Frame::new(CARD.0, CARD.1, &px).unwrap();
    hash(&Pyramid::of(frame), &Quad::whole(CARD.0, CARD.1))
}

fn index(seeds: std::ops::Range<u64>) -> Index {
    let images = seeds
        .map(|seed| Image {
            name: format!("Card {seed:02}"),
            hash: scan_hash(seed),
            printing: Printing {
                scryfall_id: [seed as u8; 16],
                set: 0,
                art: seed as u32,
                number: seed.to_string(),
            },
        })
        .collect();
    Index::build(0, vec!["tst".into()], images)
}

fn corner_error(found: &Quad, truth: &Quad) -> f32 {
    // The found outline's corners may start at any corner of the truth.
    (0..4)
        .map(|k| {
            let t = truth.turned(k);
            found
                .0
                .iter()
                .zip(t.0.iter())
                .map(|(a, b)| (a.x - b.x).hypot(a.y - b.y))
                .fold(0.0, f32::max)
        })
        .fold(f32::MAX, f32::min)
}

#[test]
fn the_outline_found_is_the_card_s() {
    for (seed, degrees) in [(1, 0.0), (2, 7.0), (3, -15.0)] {
        let truth = upright(480.0, 360.0, 1.4, degrees);
        let px = framed(&card(seed), truth);
        let found = detect(Frame::new(960, 720, &px).unwrap());
        let best = found
            .iter()
            .map(|q| corner_error(q, &truth))
            .fold(f32::MAX, f32::min);
        // At 320 px wide a Hough bin is 3 frame pixels, and a degree moves the
        // far end of a side 6 more.
        assert!(
            best < 24.0,
            "seed {seed} at {degrees}°: nearest outline {best:.1} px off"
        );
    }
}

#[test]
fn a_card_hashes_near_its_scan_and_far_from_others() {
    let truth = upright(480.0, 360.0, 1.4, 0.0);
    let px = framed(&card(4), truth);
    let pyramid = Pyramid::of(Frame::new(960, 720, &px).unwrap());
    let h = hash(&pyramid, &truth);
    assert!(
        h.distance(&scan_hash(4)) <= 24,
        "own scan at {}",
        h.distance(&scan_hash(4))
    );
    for other in 5..15 {
        assert!(
            h.distance(&scan_hash(other)) >= 80,
            "card {other} at {}",
            h.distance(&scan_hash(other))
        );
    }
}

#[test]
fn the_scanner_names_the_card_then_tracks_it() {
    let mut scanner = Scanner::new(index(0..20));
    for (seed, degrees) in [(6, 0.0), (11, 180.0), (17, 90.0), (3, 8.0)] {
        let px = framed(&card(seed), upright(480.0, 360.0, 1.3, degrees));
        let frame = Frame::new(960, 720, &px).unwrap();
        let blank = [0u8; 16 * 16 * 4];
        scanner.scan(Frame::new(16, 16, &blank).unwrap(), None);
        let Answer::Card(found) = scanner.scan(frame, None) else {
            panic!("card {seed} at {degrees}° not found");
        };
        assert_eq!(
            scanner.index().name_of(found.entry),
            format!("Card {seed:02}")
        );
        assert!(matches!(found.printing, Pick::One(ref p) if p.number == seed.to_string()));
        assert!(!found.tracked);
        let Answer::Card(again) = scanner.scan(frame, None) else {
            panic!("card {seed} lost on the next frame");
        };
        assert!(again.tracked, "card {seed} found again rather than tracked");
    }
}

#[test]
fn no_card_is_no_card() {
    let mut scanner = Scanner::new(index(0..20));
    let table: Vec<u8> = (0..960 * 720).flat_map(|_| TABLE).collect();
    assert!(matches!(
        scanner.scan(Frame::new(960, 720, &table).unwrap(), None),
        Answer::Nothing
    ));
    // A card not in the index is at most unsure, never some other card.
    let px = framed(&card(99), upright(480.0, 360.0, 1.3, 0.0));
    let answer = scanner.scan(Frame::new(960, 720, &px).unwrap(), None);
    assert!(!matches!(answer, Answer::Card(_)), "{answer:?}");
}

#[test]
fn a_printing_shared_by_two_sets_is_not_guessed() {
    let h = scan_hash(7);
    let printing = |set: u16, number: &str| Printing {
        scryfall_id: [set as u8; 16],
        set,
        art: 7,
        number: number.into(),
    };
    let mut images: Vec<Image> = ["lea", "leb"]
        .iter()
        .enumerate()
        .map(|(i, _)| Image {
            name: "Card 07".into(),
            hash: h,
            printing: printing(i as u16, "7"),
        })
        .collect();
    images.extend((20..30).map(|seed| Image {
        name: format!("Card {seed}"),
        hash: scan_hash(seed),
        printing: Printing {
            scryfall_id: [seed as u8; 16],
            set: 0,
            art: seed as u32,
            number: seed.to_string(),
        },
    }));
    let mut scanner = Scanner::new(Index::build(0, vec!["lea".into(), "leb".into()], images));
    let px = framed(&card(7), upright(480.0, 360.0, 1.3, 0.0));
    let frame = Frame::new(960, 720, &px).unwrap();
    let Answer::Card(found) = scanner.scan(frame, None) else {
        panic!("not found");
    };
    assert!(
        matches!(found.printing, Pick::Undecided(ref ps) if ps.len() == 2),
        "{:?}",
        found.printing
    );
    let Answer::Card(found) = scanner.scan(frame, Some("leb")) else {
        panic!("not found");
    };
    assert!(
        matches!(found.printing, Pick::One(ref p) if p.set == 1),
        "{:?}",
        found.printing
    );
}
