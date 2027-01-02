//! `bench <index.bin> <fixtures dir> [remembered set]`: the six fixture frames,
//! each as framed and harmed the ways a camera harms a card, scanned cold and
//! then again as the next frame of a live feed.
//!
//! The fixtures are Scryfall's own scans, so as framed they are the easy case:
//! the harms are what make it a bench. Real phone photos are the real one.

use gitaxian_probe_hash::{Answer, Frame, Index, Pick, Scanner};
use std::time::Instant;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

/// Slug, card name, and the fixture's printing (its Scryfall image's id).
const CARDS: &[(&str, &str, &str)] = &[
    (
        "lotus",
        "Black Lotus",
        "b0faa7f2-b547-42c4-a810-839da50dadfe",
    ),
    (
        "counterspell",
        "Counterspell",
        "0df55e3f-14de-46ef-b6b1-616618724d9e",
    ),
    ("shock", "Shock", "59fa8e8d-bcb8-47bf-b71a-df11c8d0f2c9"),
    (
        "llanowar",
        "Llanowar Elves",
        "73542493-cd0b-4bb7-a5b8-8f889c76e4d6",
    ),
    (
        "swords",
        "Swords to Plowshares",
        "386ea9eb-abc1-4862-aa2d-8fb808d79490",
    ),
    (
        "thoughtseize",
        "Thoughtseize",
        "65b7275a-5305-42e6-b5c3-8b88568b4e28",
    ),
];

const BACKGROUND: [u8; 4] = [0x2b, 0x2b, 0x30, 255];

struct Image {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

impl Image {
    fn at(&self, x: f32, y: f32) -> [u8; 4] {
        let (x, y) = (x.round(), y.round());
        if x < 0.0 || y < 0.0 || x >= self.width as f32 || y >= self.height as f32 {
            return BACKGROUND;
        }
        let i = (y as usize * self.width + x as usize) * 4;
        self.rgba[i..i + 4].try_into().unwrap()
    }

    /// Each output pixel from the source pixel `from` maps it to.
    fn warp(&self, width: usize, height: usize, from: impl Fn(f32, f32) -> (f32, f32)) -> Image {
        let mut rgba = Vec::with_capacity(width * height * 4);
        for y in 0..height {
            for x in 0..width {
                let (sx, sy) = from(x as f32, y as f32);
                rgba.extend_from_slice(&self.at(sx, sy));
            }
        }
        Image {
            width,
            height,
            rgba,
        }
    }

    fn map(&self, f: impl Fn(usize, usize, [u8; 4]) -> [u8; 4]) -> Image {
        let mut rgba = self.rgba.clone();
        for (i, px) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *px = f(i % self.width, i / self.width, *px);
        }
        Image {
            width: self.width,
            height: self.height,
            rgba,
        }
    }
}

fn load(path: &std::path::Path) -> Image {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut d = zune_jpeg::JpegDecoder::new_with_options(
        std::io::Cursor::new(bytes),
        DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA),
    );
    let rgba = d.decode().unwrap();
    let (width, height) = d.dimensions().unwrap();
    Image {
        width,
        height,
        rgba,
    }
}

/// A repeatable noise: the same frame every run.
fn noise(x: usize, y: usize) -> f32 {
    let mut h = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    h ^= h >> 31;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 29;
    (h % 1000) as f32 / 1000.0 - 0.5
}

fn harms(frame: &Image) -> Vec<(&'static str, Image)> {
    let (w, h) = (frame.width as f32, frame.height as f32);
    let (cx, cy) = (w / 2.0, h / 2.0);
    let rotate = |deg: f32| {
        let (s, c) = deg.to_radians().sin_cos();
        move |x: f32, y: f32| {
            (
                cx + (x - cx) * c + (y - cy) * s,
                cy - (x - cx) * s + (y - cy) * c,
            )
        }
    };
    let blur = {
        let r = 2isize;
        frame.map(|x, y, _| {
            let mut sum = [0u32; 4];
            let mut n = 0;
            for dy in -r..=r {
                for dx in -r..=r {
                    let p = frame.at((x as isize + dx) as f32, (y as isize + dy) as f32);
                    for c in 0..4 {
                        sum[c] += u32::from(p[c]);
                    }
                    n += 1;
                }
            }
            sum.map(|s| (s / n) as u8)
        })
    };
    vec![
        (
            "as framed",
            frame.warp(frame.width, frame.height, |x, y| (x, y)),
        ),
        (
            "tilted 8°",
            frame.warp(frame.width, frame.height, rotate(8.0)),
        ),
        (
            "tilted -17°",
            frame.warp(frame.width, frame.height, rotate(-17.0)),
        ),
        (
            "upside down",
            frame.warp(frame.width, frame.height, rotate(180.0)),
        ),
        // The frame turned too, so it is 960x1280 with the card lying down.
        (
            "sideways",
            frame.warp(frame.height, frame.width, |x, y| (y, h - 1.0 - x)),
        ),
        (
            "perspective",
            // Tipped away at the top, as a camera held low sees it: a true
            // projection, straight edges staying straight.
            frame.warp(frame.width, frame.height, |x, y| {
                let w = 1.0 - 0.35 * (y - cy) / h;
                (cx + (x - cx) / w, cy + (y - cy) / w)
            }),
        ),
        (
            "small",
            frame.warp(frame.width, frame.height, |x, y| {
                (cx + (x - cx) * 1.8, cy + (y - cy) * 1.8)
            }),
        ),
        (
            "dark and noisy",
            frame.map(|x, y, p| {
                let n = 40.0 * noise(x, y);
                [0, 1, 2, 3].map(|c| {
                    if c == 3 {
                        255
                    } else {
                        (f32::from(p[c]) * 0.45 + n).clamp(0.0, 255.0) as u8
                    }
                })
            }),
        ),
        (
            "glare",
            frame.map(|x, y, p| {
                let d = ((x as f32 - cx - 60.0).powi(2) + (y as f32 - cy + 90.0).powi(2)).sqrt();
                let g = 230.0 * (-(d / 90.0).powi(2)).exp();
                [0, 1, 2, 3].map(|c| {
                    if c == 3 {
                        255
                    } else {
                        (f32::from(p[c]) + g).min(255.0) as u8
                    }
                })
            }),
        ),
        ("blurred", blur),
        (
            "thumb over it",
            frame.map(|x, y, p| {
                let thumb = ((x as f32 - cx - 120.0) / 110.0).powi(2)
                    + ((y as f32 - cy - 240.0) / 150.0).powi(2)
                    < 1.0;
                if thumb {
                    [196, 150, 128, 255]
                } else {
                    p
                }
            }),
        ),
    ]
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let bytes = std::fs::read(&args[1]).unwrap();
    let index = Index::parse(&bytes).unwrap();
    let remembered = args.get(3).map(String::as_str);
    eprintln!(
        "{} names, {} hashes, {} printings",
        index.name_count(),
        index.entries(),
        index.printing_count()
    );
    let mut scanner = Scanner::new(index);
    let (mut named, mut exact, mut wrong_printing, mut wrong_name, mut total) = (0, 0, 0, 0, 0);
    for (slug, name, id) in CARDS {
        let frame = load(&std::path::Path::new(&args[2]).join(format!("{slug}-frame.jpg")));
        for (harm, image) in harms(&frame) {
            total += 1;
            let f = Frame::new(image.width, image.height, &image.rgba).unwrap();
            // The same frames for hash/bench-wasm.mjs, to time the wasm build.
            if let Ok(dir) = std::env::var("BENCH_DUMP") {
                let mut out = Vec::with_capacity(8 + image.rgba.len());
                out.extend((image.width as u32).to_le_bytes());
                out.extend((image.height as u32).to_le_bytes());
                out.extend(&image.rgba);
                std::fs::write(format!("{dir}/{slug}-{harm}.rgba"), out).unwrap();
            }
            scanner.forget();
            let t0 = Instant::now();
            let answer = scanner.scan(f, remembered);
            let cold = t0.elapsed();
            let t1 = Instant::now();
            let again = scanner.scan(f, remembered);
            let tracked = t1.elapsed();
            let line = match &answer {
                Answer::Nothing => "nothing card-shaped".to_string(),
                Answer::Unsure { nearest, .. } => format!(
                    "unsure: {} d={} margin={}",
                    scanner.index().name_of(nearest.best.entry),
                    nearest.best.distance,
                    nearest.margin()
                ),
                Answer::Card(c) => {
                    let got = scanner.index().name_of(c.entry);
                    if got == *name {
                        named += 1;
                    } else {
                        wrong_name += 1;
                    }
                    let hex = |p: &gitaxian_probe_hash::Printing| {
                        p.scryfall_id
                            .iter()
                            .map(|b| format!("{b:02x}"))
                            .collect::<String>()
                    };
                    let want = id.replace('-', "");
                    let printing = match &c.printing {
                        Pick::One(p) if hex(p) == want => {
                            exact += 1;
                            format!("exact {} {}", scanner.index().set(p), p.number)
                        }
                        Pick::One(p) => {
                            wrong_printing += 1;
                            format!("WRONG {} {}", scanner.index().set(p), p.number)
                        }
                        Pick::InSet { printings, .. } | Pick::Undecided(printings) => {
                            let has = printings.iter().any(|p| hex(p) == want);
                            if !has {
                                wrong_printing += 1;
                            }
                            let sets: std::collections::BTreeSet<&str> =
                                printings.iter().map(|p| scanner.index().set(p)).collect();
                            format!(
                                "declined among {} ({}){}",
                                printings.len(),
                                sets.into_iter().take(6).collect::<Vec<_>>().join(","),
                                if has { "" } else { " WITHOUT IT" }
                            )
                        }
                    };
                    format!("{got} d={} margin={} {printing}", c.distance, c.margin)
                }
            };
            let again = match again {
                Answer::Card(c) if c.tracked => "tracked",
                Answer::Card(_) => "refound",
                _ => "lost",
            };
            println!(
                "{slug:13} {harm:15} {line:70} cold {:>6.1?} next {:>6.1?} {again}",
                cold, tracked
            );
        }
    }
    // Frames with no card in them, which must never come back as one.
    let mut invented = 0;
    let (w, h) = (1280, 960);
    let table: Vec<u8> = (0..w * h).flat_map(|_| BACKGROUND).collect();
    let noisy: Vec<u8> = (0..w * h)
        .flat_map(|i| {
            let n = (128.0 + 250.0 * noise(i % w, i / w)).clamp(0.0, 255.0) as u8;
            [n, n / 2, 255 - n, 255]
        })
        .collect();
    let stripes: Vec<u8> = (0..w * h)
        .flat_map(|i| {
            let v = if (i % w / 90 + i / w / 130) % 2 == 0 {
                30
            } else {
                220
            };
            [v, v, v, 255]
        })
        .collect();
    for (what, px) in [
        ("bare table", &table),
        ("noise", &noisy),
        ("checkerboard", &stripes),
    ] {
        scanner.forget();
        let answer = scanner.scan(Frame::new(w, h, px).unwrap(), remembered);
        let said = match &answer {
            Answer::Nothing => "nothing card-shaped".to_string(),
            Answer::Unsure { nearest, .. } => format!("unsure, d={}", nearest.best.distance),
            Answer::Card(c) => {
                invented += 1;
                format!("INVENTED {}", scanner.index().name_of(c.entry))
            }
        };
        println!("{what:29} {said}");
    }
    println!(
        "\n{total} frames: {named} named right, {wrong_name} named wrong, {exact} exact printing, {wrong_printing} printing wrong; {invented} cards invented where there was none"
    );
}
