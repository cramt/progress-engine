//! The web host's acceptance check.
//!
//! `engine/tests/engine.rs` holds the native host to every fixture's card name
//! and to a printing with its art, 6/6 each, from the case table both share
//! (`engine/tests/support/cases.rs`). The web host runs the same engine through
//! a different execution model, so it is held to the same two numbers for every
//! tier - and nothing short of a real, cross-origin-isolated browser can run it.
//! `run.sh` builds this, serves it and drives headless Chromium once per tier;
//! the page decodes the frames and hands them to [`check`], which fails unless
//! both numbers hold for the tier it booted. The exact printing is reported, not
//! held: among same-art printings it is the catalogue's order.
//!
//! Empty on native targets, so the workspace still builds and tests there.
#![cfg(target_arch = "wasm32")]

use std::fmt::Write as _;
use std::rc::Rc;

use anyhow::{anyhow, bail, Result};
use gitaxian_probe_engine::{Engine, EngineConfig, Image, Tier};
use js_sys::{Reflect, Uint8Array};
use wasm_bindgen::prelude::*;

#[path = "../../engine/tests/support/cases.rs"]
mod cases;
use cases::{Case, CASES};

/// `frames` maps each slug to `{ rgba: Uint8Array, width, height }`. Resolves
/// to a report the runner prints, or rejects with why the check failed.
#[wasm_bindgen]
pub async fn check(base: String, tier: String, frames: JsValue) -> Result<String, JsValue> {
    run(base, tier, frames)
        .await
        .map_err(|e| js_sys::Error::new(&format!("{e:#}")).into())
}

async fn run(base: String, tier: String, frames: JsValue) -> Result<String> {
    let model = Tier::from_name(&tier)?;
    let mut report = String::new();
    let stages = Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
    let seen = stages.clone();
    let t0 = now();

    let mut engine = Engine::open(EngineConfig {
        base,
        model,
        on_progress: Some(Rc::new(move |p| {
            let mut seen = seen.borrow_mut();
            if seen.last() != Some(&p.stage) {
                seen.push(p.stage);
            }
        })),
        ..EngineConfig::default()
    })
    .await?;
    let boot_ms = now() - t0;
    writeln!(
        report,
        "Delver X {} (fingerprint {}), tier {tier}, booted in {boot_ms:.0} ms via {}",
        engine.version(),
        engine.fingerprint(),
        stages.borrow().join(" > ")
    )?;

    let rows = engine.query("SELECT count(*) FROM data.cards").await?;
    writeln!(report, "catalogue: {} cards", rows[0][0])?;

    let lotus = engine
        .query(
            "SELECT c._id FROM data.cards c JOIN data.names n ON n._id = c.name \
             WHERE n.name = 'Black Lotus' LIMIT 1",
        )
        .await?;
    let id: i64 = lotus[0][0].parse()?;
    let card = engine
        .card_by_id(id)
        .await?
        .ok_or_else(|| anyhow!("no card {id}"))?;
    if card.name != "Black Lotus" {
        bail!("card_by_id({id}) is {}, not Black Lotus", card.name);
    }

    let decoded = CASES
        .iter()
        .map(|case| Ok((case, decode(&frames, case.slug)?)))
        .collect::<Result<Vec<_>>>()?;

    let (mut names, mut arts, mut printings) = (0, 0, 0);
    for (case, (rgba, width, height)) in &decoded {
        let image = Image {
            data: rgba,
            width: *width,
            height: *height,
        };

        if case.slug == "lotus" {
            let quad = engine.locate(&image).await?;
            if quad.map_or(0, |q| q.len()) != 4 {
                bail!("locate() found no card quad on the lotus frame");
            }
        }

        let t = now();
        let found = engine.recognize(&image).await?;
        let ms = now() - t;
        let Some(card) = found.first() else {
            bail!("{}: nothing recognised", case.name);
        };
        let edition = engine
            .card_by_id(card.data_id)
            .await?
            .map(|c| c.edition)
            .unwrap_or_default();
        if card.name == case.name {
            names += 1;
            arts += usize::from(case.right_art(&edition));
            printings += usize::from(edition == case.edition);
        }
        writeln!(
            report,
            "  {:<22} -> {} / {edition}  ({ms:.0} ms)",
            case.name, card.name
        )?;
    }

    feed(&mut engine, &decoded, &mut report).await?;

    engine.close();
    if engine.query("SELECT 1").await.is_ok() {
        bail!("a closed engine still answered a query");
    }

    write!(
        report,
        "card name {names}/{n}, art {arts}/{n}, exact printing {printings}/{n}",
        n = CASES.len()
    )?;
    if names != CASES.len() {
        bail!("card-name accuracy regressed for {tier}\n{report}");
    }
    if arts != CASES.len() {
        bail!("a card landed on a printing with other art for {tier}\n{report}");
    }
    Ok(report)
}

fn now() -> f64 {
    js_sys::Date::now()
}

fn js(e: JsValue) -> anyhow::Error {
    anyhow!("{e:?}")
}

type Frame = (Vec<u8>, u32, u32);

/// `frames[slug]` as RGBA and its size.
fn decode(frames: &JsValue, slug: &str) -> Result<Frame> {
    let frame = Reflect::get(frames, &slug.into()).map_err(js)?;
    if frame.is_undefined() {
        bail!("no frame for {slug}");
    }
    let rgba = Uint8Array::new(&Reflect::get(&frame, &"rgba".into()).map_err(js)?).to_vec();
    let dim = |k: &str| -> Result<u32> {
        Reflect::get(&frame, &k.into())
            .map_err(js)?
            .as_f64()
            .map(|v| v as u32)
            .ok_or_else(|| anyhow!("{slug}: no {k}"))
    };
    Ok((rgba, dim("width")?, dim("height")?))
}

/// The six cards as a live feed, an empty table between each, as Curator's
/// collection scan pushes them: every card the engine says is in a frame
/// (`keep_time` 0) has to be the card that is. The engine says a frame is done
/// before it writes what it found, and reading that early used to answer a
/// frame with the one before it (FINDINGS.md §12, *A frame at a time*).
async fn feed(engine: &mut Engine, cases: &[(&Case, Frame)], report: &mut String) -> Result<()> {
    let (_, (lotus, width, height)) = &cases[0];
    // The fixtures' own backdrop, #2b2b30.
    let table: Vec<u8> = lotus
        .chunks(4)
        .flat_map(|_| [0x2b, 0x2b, 0x30, 0xff])
        .collect();
    let mut frames: Vec<(&str, &[u8])> = Vec::new();
    for (case, (rgba, _, _)) in cases {
        frames.push(("", &table));
        frames.extend([(case.name, rgba.as_slice()), (case.name, rgba.as_slice())]);
    }

    let t = now();
    let mut seen = Vec::new();
    for (i, (want, rgba)) in frames.iter().enumerate() {
        let image = Image {
            data: rgba,
            width: *width,
            height: *height,
        };
        for card in engine.watch(&image, i == 0).await? {
            if card.keep_time != 0 {
                continue;
            }
            if card.name != *want {
                bail!(
                    "frame {i} of the feed shows {}, but the engine reported {} in it",
                    if want.is_empty() { "nothing" } else { want },
                    card.name
                );
            }
            seen.push(card.name);
        }
    }
    for (case, _) in cases {
        if !seen.iter().any(|s| s == case.name) {
            bail!("the feed never reported {} in a frame it was in", case.name);
        }
    }
    writeln!(
        report,
        "feed: {} frames, every card in view reported in its own frame ({:.0} ms a frame)",
        frames.len(),
        (now() - t) / frames.len() as f64
    )?;
    Ok(())
}
