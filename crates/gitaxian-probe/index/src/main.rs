//! `probe-index <out.bin>`: every paper printing's image from Scryfall, hashed
//! into the index the hash scanner looks cards up in.
//!
//! The images are kept in a cache (`$XDG_CACHE_HOME/gitaxian-probe-index`, or
//! `--cache`), so a rebuild after a new set downloads only that set, and a
//! change to the hash rehashes without downloading anything. Scryfall's image
//! origin has no rate limit (<https://scryfall.com/docs/api/rate-limits>); the
//! API, asked once for where the bulk file is, does.

use facet::Facet;
use flate2::read::GzDecoder;
use gitaxian_probe_hash::{hash, Frame, Image, Index, Printing, Pyramid, Quad};
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

type Result<T> = std::result::Result<T, String>;

const USER_AGENT: &str = "gitaxian-probe-index/0.1";
/// Downloads at once: enough to keep the origin busy, few enough to be polite.
const WORKERS: usize = 16;
/// Scryfall rebuilds its bulk files daily, so a day-old copy is as new as any.
const BULK_MAX_AGE: Duration = Duration::from_secs(24 * 3600);

#[derive(Facet)]
struct BulkData {
    jsonl_download_uri: String,
}

#[derive(Facet)]
struct Card {
    id: String,
    name: String,
    set: String,
    collector_number: String,
    digital: bool,
    layout: String,
    image_status: String,
    games: Vec<String>,
    illustration_id: Option<String>,
    image_uris: Option<Uris>,
    card_faces: Option<Vec<Face>>,
}

#[derive(Facet)]
struct Face {
    illustration_id: Option<String>,
    image_uris: Option<Uris>,
}

#[derive(Facet)]
struct Uris {
    small: String,
}

/// Not cards a collection holds, or no picture of the card to hash.
const SKIPPED_LAYOUTS: &[&str] = &["art_series", "token", "double_faced_token", "emblem"];
const SKIPPED_IMAGES: &[&str] = &["missing", "placeholder"];

/// One image to hash: a printing's, or one face's of a card with two.
struct Job {
    name: String,
    printing: Printing,
    url: String,
    file: PathBuf,
}

fn main() {
    if let Err(e) = run() {
        eprintln!("probe-index: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let mut out = None;
    let mut cache = None;
    let mut sets: Option<Vec<String>> = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--cache" => cache = Some(PathBuf::from(args.next().ok_or("--cache needs a path")?)),
            // A quick index of a few sets, to try a change on.
            "--sets" => {
                let list = args.next().ok_or("--sets needs a list")?;
                sets = Some(list.split(',').map(str::to_owned).collect());
            }
            _ if out.is_none() && !arg.starts_with('-') => out = Some(PathBuf::from(arg)),
            _ => {
                return Err(format!(
                    "usage: probe-index [--cache DIR] [--sets a,b] OUT (at {arg})"
                ))
            }
        }
    }
    let out = out.ok_or("usage: probe-index [--cache DIR] [--sets a,b] OUT")?;
    let cache = match cache {
        Some(c) => c,
        None => std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
            .ok_or("no $XDG_CACHE_HOME or $HOME for the cache; pass --cache")?
            .join("gitaxian-probe-index"),
    };
    std::fs::create_dir_all(cache.join("small"))
        .map_err(|e| format!("{}: {e}", cache.display()))?;

    let bulk = bulk_file(&cache)?;
    let started = Instant::now();
    let file = std::fs::File::open(&bulk).map_err(|e| format!("{}: {e}", bulk.display()))?;
    let mut cards: Vec<Card> = Vec::new();
    for (n, line) in BufReader::new(GzDecoder::new(file)).lines().enumerate() {
        let line = line.map_err(|e| format!("{}: {e}", bulk.display()))?;
        if line.trim().is_empty() {
            continue;
        }
        cards.push(
            facet_json::from_str(&line)
                .map_err(|e| format!("{} line {}: {e}", bulk.display(), n + 1))?,
        );
    }
    eprintln!(
        "{} cards in the bulk file, read in {:.1?}",
        cards.len(),
        started.elapsed()
    );

    let mut set_codes: BTreeMap<String, u16> = BTreeMap::new();
    let mut arts: HashMap<String, u32> = HashMap::new();
    let mut jobs = Vec::new();
    for card in cards {
        if card.digital
            || !card.games.iter().any(|g| g == "paper")
            || SKIPPED_LAYOUTS.contains(&card.layout.as_str())
            || SKIPPED_IMAGES.contains(&card.image_status.as_str())
            || sets.as_ref().is_some_and(|s| !s.contains(&card.set))
        {
            continue;
        }
        let next = set_codes.len() as u16;
        let set = *set_codes.entry(card.set.clone()).or_insert(next);
        let scryfall_id = uuid(&card.id)?;
        let images: Vec<(String, String, Option<String>)> =
            match (&card.image_uris, &card.card_faces) {
                (Some(uris), _) => vec![(
                    uris.small.clone(),
                    card.id.clone(),
                    card.illustration_id.clone(),
                )],
                (None, Some(faces)) => faces
                    .iter()
                    .enumerate()
                    .filter_map(|(i, f)| {
                        let u = f.image_uris.as_ref()?;
                        Some((
                            u.small.clone(),
                            format!("{}-{i}", card.id),
                            f.illustration_id.clone(),
                        ))
                    })
                    .collect(),
                (None, None) => Vec::new(),
            };
        for (url, stem, illustration) in images {
            // No illustration id: a painting of its own.
            let key = illustration.unwrap_or_else(|| format!("image {stem}"));
            let next = arts.len() as u32;
            let art = *arts.entry(key).or_insert(next);
            jobs.push(Job {
                name: card.name.clone(),
                printing: Printing {
                    scryfall_id,
                    set,
                    art,
                    number: card.collector_number.clone(),
                },
                url,
                file: cache.join("small").join(format!("{stem}.jpg")),
            });
        }
    }
    let cached = jobs.iter().filter(|j| j.file.exists()).count();
    eprintln!(
        "{} images, {} cached, {} to download",
        jobs.len(),
        cached,
        jobs.len() - cached
    );

    let images = hash_all(jobs)?;
    let mut sets: Vec<(String, u16)> = set_codes.into_iter().collect();
    sets.sort_by_key(|(_, i)| *i);
    let built = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs();
    let index = Index::build(built, sets.into_iter().map(|(c, _)| c).collect(), images);
    let bytes = index.to_bytes();
    std::fs::write(&out, &bytes).map_err(|e| format!("{}: {e}", out.display()))?;
    eprintln!(
        "{}: {} names, {} hashes, {} printings, {:.1} MB, in {:.1?}",
        out.display(),
        index.name_count(),
        index.entries(),
        index.printing_count(),
        bytes.len() as f64 / 1e6,
        started.elapsed()
    );
    Ok(())
}

/// The downloads and the hashing, `WORKERS` at a time, in the order given.
fn hash_all(jobs: Vec<Job>) -> Result<Vec<Image>> {
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<Image>>> = Mutex::new((0..jobs.len()).map(|_| None).collect());
    let failures: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let started = Instant::now();
    std::thread::scope(|s| {
        for _ in 0..WORKERS {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(job) = jobs.get(i) else { break };
                match image(job) {
                    Ok(img) => results.lock().expect("no worker panics")[i] = Some(img),
                    Err(e) => failures.lock().expect("no worker panics").push(e),
                }
                let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                if n.is_multiple_of(5000) {
                    let rate = n as f64 / started.elapsed().as_secs_f64();
                    eprintln!("{n}/{} at {rate:.0}/s", jobs.len());
                }
            });
        }
    });
    let failures = failures.into_inner().expect("no worker panics");
    for f in failures.iter().take(20) {
        eprintln!("skipped: {f}");
    }
    // A few images Scryfall cannot serve right now are not worth a failed
    // build; losing more than that is the origin or the network.
    if failures.len() * 1000 > jobs.len() {
        return Err(format!(
            "{} of {} images failed",
            failures.len(),
            jobs.len()
        ));
    }
    Ok(results
        .into_inner()
        .expect("no worker panics")
        .into_iter()
        .flatten()
        .collect())
}

fn image(job: &Job) -> Result<Image> {
    let bytes = match std::fs::read(&job.file) {
        Ok(b) => b,
        Err(_) => {
            let b = get(&job.url)?;
            let partial = job.file.with_extension("partial");
            std::fs::write(&partial, &b).map_err(|e| format!("{}: {e}", partial.display()))?;
            std::fs::rename(&partial, &job.file)
                .map_err(|e| format!("{}: {e}", job.file.display()))?;
            b
        }
    };
    let (width, height, rgba) = decode(&bytes).map_err(|e| format!("{}: {e}", job.url))?;
    let frame =
        Frame::new(width, height, &rgba).ok_or_else(|| format!("{}: empty image", job.url))?;
    Ok(Image {
        name: job.name.clone(),
        hash: hash(&Pyramid::of(frame), &Quad::whole(width, height)),
        printing: job.printing.clone(),
    })
}

fn decode(jpeg: &[u8]) -> Result<(usize, usize, Vec<u8>)> {
    let mut d = zune_jpeg::JpegDecoder::new_with_options(
        std::io::Cursor::new(jpeg),
        DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA),
    );
    let rgba = d.decode().map_err(|e| e.to_string())?;
    let (w, h) = d.dimensions().ok_or("no dimensions")?;
    Ok((w, h, rgba))
}

/// The default-cards bulk file, every printing in English, gzipped JSON lines,
/// fetched again once a day old.
fn bulk_file(cache: &Path) -> Result<PathBuf> {
    let file = cache.join("default-cards.jsonl.gz");
    let fresh = std::fs::metadata(&file)
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().is_ok_and(|age| age < BULK_MAX_AGE));
    if fresh {
        return Ok(file);
    }
    let meta = get("https://api.scryfall.com/bulk-data/default-cards")?;
    let meta: BulkData = facet_json::from_str(&String::from_utf8_lossy(&meta))
        .map_err(|e| format!("bulk-data: {e}"))?;
    eprintln!("downloading {}", meta.jsonl_download_uri);
    let mut response = ureq::get(&meta.jsonl_download_uri)
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(|e| format!("{}: {e}", meta.jsonl_download_uri))?;
    let partial = file.with_extension("partial");
    let mut out =
        std::fs::File::create(&partial).map_err(|e| format!("{}: {e}", partial.display()))?;
    std::io::copy(&mut response.body_mut().as_reader(), &mut out)
        .map_err(|e| format!("{}: {e}", meta.jsonl_download_uri))?;
    std::fs::rename(&partial, &file).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(file)
}

fn get(url: &str) -> Result<Vec<u8>> {
    let mut response = ureq::get(url)
        .header("User-Agent", USER_AGENT)
        .header("Accept", "*/*")
        .call()
        .map_err(|e| format!("{url}: {e}"))?;
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .read_to_end(&mut bytes)
        .map_err(|e| format!("{url}: {e}"))?;
    Ok(bytes)
}

fn uuid(id: &str) -> Result<[u8; 16]> {
    let hex: String = id.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 {
        return Err(format!("not a Scryfall id: {id}"));
    }
    let mut out = [0u8; 16];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16)
            .map_err(|_| format!("not a Scryfall id: {id}"))?;
    }
    Ok(out)
}
