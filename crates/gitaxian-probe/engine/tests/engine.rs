//! End-to-end against the real engine, inside the sandbox.
//!
//! The engine downloads itself on first use and is cached from then on, so the
//! only reason to skip is having neither a network nor a cache.
//!
//! One engine for the whole run: booting costs ~5s and 32 OS threads, so the
//! cases share an instance rather than each paying for their own.

#[path = "support/cases.rs"]
mod cases;
mod skip;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use gitaxian_probe_engine::{Bundle, Engine, EngineConfig, Image, Source, Tier};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Whether the engine's files can be had at all. A fetch that works but an
/// engine that will not boot is a failure, not a skip.
fn ready() -> bool {
    match Bundle::fetch(&Source::default(), Tier::Alpha, None) {
        Ok(_) => true,
        Err(e) => {
            skip::skipped(&format!("the engine could not be fetched: {e:#}"));
            false
        }
    }
}

/// `pthreadPoolSize=<n>` in emscripten's glue: how many workers it preallocates.
fn pthread_pool_size(core_js: &str) -> usize {
    let (_, rest) = core_js
        .split_once("pthreadPoolSize=")
        .expect("core.js names its pthread pool size");
    rest.chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .expect("the pool size is a number")
}

fn to_rgba(file: &Path) -> Option<(Vec<u8>, u32, u32)> {
    let dims = Command::new("magick")
        .args(["identify", "-format", "%w %h"])
        .arg(file)
        .output()
        .ok()?;
    if !dims.status.success() {
        return None;
    }
    let dims = String::from_utf8(dims.stdout).ok()?;
    let (w, h) = dims.trim().split_once(' ')?;
    let data = Command::new("magick")
        .arg(file)
        .args(["-depth", "8", "RGBA:-"])
        .output()
        .ok()?;
    Some((data.stdout, w.parse().ok()?, h.parse().ok()?))
}

#[test]
fn engine_boots_queries_and_recognises_alpha() {
    engine_boots_queries_and_recognises(Tier::Alpha);
}

#[test]
fn engine_boots_queries_and_recognises_lambda() {
    engine_boots_queries_and_recognises(Tier::Lambda);
}

#[test]
fn engine_boots_queries_and_recognises_gamma() {
    engine_boots_queries_and_recognises(Tier::Gamma);
}

fn engine_boots_queries_and_recognises(tier: Tier) {
    if !ready() {
        return;
    }
    let mut engine = Engine::open(EngineConfig {
        model: tier,
        ..Default::default()
    })
    .expect("engine should boot");

    // The build sizes its own pool (32 up to 2.24, 16 from 2.25), and the host
    // owes it every one.
    let core_js = Bundle::fetch(&Source::default(), tier, None)
        .unwrap()
        .core_js;
    assert_eq!(
        engine.worker_count(),
        pthread_pool_size(&core_js),
        "every pthread core.js preallocates is running"
    );

    // The catalogue is deserialised into the `data` schema, so queries must be
    // schema-qualified: unqualified `cards` is the user's empty collection.
    let rows = engine.query("SELECT count(*) FROM data.cards").unwrap();
    let count: i64 = rows[0][0].parse().unwrap();
    assert!(
        count > 100_000,
        "expected a populated catalogue, got {count} cards"
    );

    let lotus = engine
        .query(
            "SELECT c._id FROM data.cards c JOIN data.names n ON n._id = c.name \
             WHERE n.name = 'Black Lotus' LIMIT 1",
        )
        .unwrap();
    let id: i64 = lotus[0][0].parse().unwrap();
    assert_eq!(engine.card_by_id(id).unwrap().unwrap().name, "Black Lotus");

    let frame = root().join(".fixtures/lotus-frame.jpg");
    let Some((data, width, height)) = frame.exists().then(|| to_rgba(&frame)).flatten() else {
        skip::skipped("no lotus frame; run .fixtures/fetch-cards.sh inside `nix develop`");
        return;
    };
    let image = Image {
        data: &data,
        width,
        height,
    };

    let quad = engine
        .locate(&image)
        .unwrap()
        .expect("locate() should find the card quad");
    assert_eq!(quad.len(), 4);

    let found = engine.recognize(&image).unwrap();
    assert!(!found.is_empty(), "recognize() found nothing");
    assert_eq!(found[0].name, "Black Lotus");
    // A printing with the Alpha art, not Alpha's number: among same-art
    // reprints the catalogue picks (support/cases.rs).
    let edition = engine
        .card_by_id(found[0].data_id)
        .unwrap()
        .map(|c| c.edition)
        .unwrap_or_default();
    let lotus = &cases::CASES[0];
    assert!(
        lotus.right_art(&edition),
        "Black Lotus landed on {edition} (#{}), which has other art",
        found[0].number
    );

    engine.close();
    let err = engine.query("SELECT 1").unwrap_err().to_string();
    assert!(err.contains("engine is closed"), "{err}");
}

/// Every fixture to its card, and to a printing with the art it was scanned from
/// (`support/cases.rs`): 6/6 on both since FINDINGS.md §13 first measured the
/// Node harness on 1.76.beta. Which of the same-art printings it lands on is the
/// catalogue's order, not the engine's eye, so the exact printing is printed and
/// not held (4/6 up to 2.24, 2/6 on 2.25). A pin merges when this passes, so it
/// holds what a build must keep, and the sandbox must not move it either.
#[test]
fn accuracy_matches_the_node_harness() {
    if !ready() {
        return;
    }
    let fixtures: Vec<_> = cases::CASES
        .iter()
        .filter_map(|case| {
            let file = root().join(format!(".fixtures/{}-frame.jpg", case.slug));
            to_rgba(&file).map(|img| (case, img))
        })
        .collect();
    if fixtures.len() != cases::CASES.len() {
        skip::skipped(
            "not all six frames decoded; run .fixtures/fetch-cards.sh inside `nix develop`",
        );
        return;
    }

    let mut engine = Engine::open(EngineConfig::default()).expect("engine should boot");

    let (mut names, mut arts, mut printings) = (0, 0, 0);
    for (case, (data, width, height)) in &fixtures {
        let found = engine
            .recognize(&Image {
                data,
                width: *width,
                height: *height,
            })
            .unwrap();
        let Some(card) = found.first() else {
            panic!("{}: nothing recognised", case.name);
        };
        let edition = engine
            .card_by_id(card.data_id)
            .unwrap()
            .map(|c| c.edition)
            .unwrap_or_default();
        if card.name == case.name {
            names += 1;
            arts += usize::from(case.right_art(&edition));
            printings += usize::from(edition == case.edition);
        }
        println!("  {:<22} -> {} / {edition}", case.name, card.name);
    }
    engine.close();

    let n = fixtures.len();
    println!("card name {names}/{n}, art {arts}/{n}, exact printing {printings}/{n}");
    assert_eq!(names, 6, "card-name accuracy regressed");
    assert_eq!(arts, 6, "a card landed on a printing with other art");
}

/// Each answer is to the frame that was asked about, however slow the engine
/// is. The engine says a frame is done before it has written what it found, and
/// on a loaded machine a still's first frame outlasts the app's 4 s settle
/// timeout (FINDINGS.md §12); the glue used to read too early, or push another
/// frame over the slow one, and hand one card's result to the next call - the
/// flaky 4/6 in CI. `pool_latency` holds every result back half a second after
/// its status, and the old glue then answered every other card here with the
/// card before it, as CI did.
#[test]
fn a_slow_engine_never_answers_with_the_previous_card() {
    if !ready() {
        return;
    }
    let cases = [
        ("lotus", "Black Lotus"),
        ("counterspell", "Counterspell"),
        ("llanowar", "Llanowar Elves"),
        ("shock", "Shock"),
        ("swords", "Swords to Plowshares"),
        ("thoughtseize", "Thoughtseize"),
    ];
    let fixtures: Vec<_> = cases
        .iter()
        .filter_map(|(slug, name)| {
            to_rgba(&root().join(format!(".fixtures/{slug}-frame.jpg"))).map(|img| (*name, img))
        })
        .collect();
    if fixtures.len() != cases.len() {
        skip::skipped("not all frames decoded; run .fixtures/fetch-cards.sh inside `nix develop`");
        return;
    }

    let mut engine = Engine::open(EngineConfig {
        pool_latency: Duration::from_millis(500),
        ..Default::default()
    })
    .expect("engine should boot");

    let mut answers = Vec::new();
    for (want, (data, width, height)) in &fixtures {
        let found = engine
            .recognize(&Image {
                data,
                width: *width,
                height: *height,
            })
            .unwrap();
        let got = found
            .first()
            .map_or("nothing", |c| c.name.as_str())
            .to_owned();
        println!("  {want:<22} -> {got}");
        answers.push((*want, got));
    }
    engine.close();

    for (want, got) in &answers {
        assert_eq!(got, want, "answered {answers:?}");
    }
}
