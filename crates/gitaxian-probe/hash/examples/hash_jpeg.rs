//! Prints the hash distance between JPEGs hashed whole and, for each
//! `path@x0,y0,x1,y1`, that rectangle of it. A bench aid, not a tool.
use gitaxian_probe_hash::{hash, Frame, Hash, Point, Pyramid, Quad};
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

fn load(path: &str) -> (usize, usize, Vec<u8>) {
    let bytes = std::fs::read(path).unwrap();
    let mut d = zune_jpeg::JpegDecoder::new_with_options(
        std::io::Cursor::new(bytes),
        DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA),
    );
    let px = d.decode().unwrap();
    let (w, h) = d.dimensions().unwrap();
    (w, h, px)
}

fn main() {
    let hashes: Vec<(String, Hash)> = std::env::args()
        .skip(1)
        .map(|arg| {
            let (path, rect) = arg
                .split_once('@')
                .map_or((arg.as_str(), None), |(p, r)| (p, Some(r)));
            let (w, h, px) = load(path);
            let frame = Frame::new(w, h, &px).unwrap();
            let quad = match rect {
                None => Quad::whole(w, h),
                Some(r) => {
                    let v: Vec<f32> = r.split(',').map(|s| s.parse().unwrap()).collect();
                    Quad([
                        Point::new(v[0], v[1]),
                        Point::new(v[2], v[1]),
                        Point::new(v[2], v[3]),
                        Point::new(v[0], v[3]),
                    ])
                }
            };
            let t = std::time::Instant::now();
            let pyr = Pyramid::of(frame);
            let hsh = hash(&pyr, &quad);
            eprintln!("{arg}: {w}x{h} {:?}", t.elapsed());
            (arg, hsh)
        })
        .collect();
    for (a, ha) in &hashes {
        let row: Vec<String> = hashes
            .iter()
            .map(|(_, hb)| format!("{:3}", ha.distance(hb)))
            .collect();
        println!("{} {}", row.join(" "), a.rsplit('/').next().unwrap());
    }
}
