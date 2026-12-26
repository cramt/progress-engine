//! End-to-end tests driving the real binary against a fixture deck.
//!
//! The fixture index is checked in so this needs no network and no card cache:
//! CI must be able to prove the numbers without a sync having run.
//!
//! The deck is deliberately ordinary — 36 lands, 10 one-mana accelerants, a
//! three-mana commander — because if the tool cannot get an obvious deck right,
//! nothing it says about a complicated one is worth reading.

use std::path::PathBuf;
use std::process::Command;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// The card filed under `key`, still unparsed — the index is one card per line,
/// each behind the key it is filed under.
fn entry<'a>(body: &'a str, key: &str) -> &'a str {
    body.lines()
        .find_map(|line| line.strip_prefix(key)?.strip_prefix('\t'))
        .unwrap_or_else(|| panic!("no entry for {key:?}"))
}

fn run(criteria: &str) -> std::process::Output {
    run_deck("simple-ramp.txt", criteria)
}

fn run_deck(deck: &str, criteria: &str) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture(deck))
        .arg(fixture(criteria))
        .arg("--index")
        .arg(fixture("index.jsonl"))
        .output()
        .expect("binary should run")
}

fn percent(json: &serde_json::Value, name: &str) -> f64 {
    json["criteria"]
        .as_array()
        .expect("criteria array")
        .iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("no criterion named {name}"))["percent"]
        .as_f64()
        .expect("percent is a number")
}

#[test]
fn the_ramp_deck_reports_known_numbers() {
    let out = run("simple-ramp.criteria.toml");
    assert!(
        out.status.success(),
        "should exit 0 when all assertions pass"
    );

    let json: serde_json::Value =
        serde_json::from_slice(&out.stdout).expect("stdout should be JSON");

    // The library is the deck minus the commander: 99, not 100. This is the
    // classic off-by-one, so it gets asserted.
    assert_eq!(json["library_size"], 99);
    assert_eq!(json["commanders"][0], "Marwyn, the Nurturer");
    assert_eq!(json["ok"], true);
    assert_eq!(json["failed"], 0);

    // Verified independently against a closed-form hypergeometric.
    assert!((percent(&json, "keepable opener (2-5 lands)") - 78.97).abs() < 0.01);
    assert!((percent(&json, "turn-1 accelerant") - 51.04).abs() < 0.01);
    assert!((percent(&json, "commander on turn 2") - 44.29).abs() < 0.01);
}

#[test]
fn requiring_a_second_land_by_turn_two_is_strictly_harder() {
    // The nested-prefix check. "commander on turn 2" is "turn-1 accelerant"
    // plus one more requirement, so it cannot come out higher.
    let out = run("simple-ramp.criteria.toml");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(percent(&json, "commander on turn 2") < percent(&json, "turn-1 accelerant"));
}

#[test]
fn three_routes_to_one_outcome_report_their_union() {
    // #49, end to end. The three routes in this fixture overlap badly enough
    // that adding them comes to 145%, which is the number a reader would have
    // had to compute by hand from three separate runs before a criterion could
    // say "or". The engine answers the union in the same walk.
    let out = run("any-of.criteria.toml");
    assert!(out.status.success(), "should exit 0: {:?}", out.status);
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();

    let union = percent(&json, "a route to four mana by turn 3");
    let routes = [
        percent(&json, "route: four lands"),
        percent(&json, "route: an accelerant and three lands"),
        percent(&json, "route: two lands and a ramp spell"),
    ];
    let sum: f64 = routes.iter().sum();
    assert!(sum > 100.0, "the routes overlap enough to matter: {sum}");
    assert!(union <= 100.0, "a probability, not a total: {union}");
    assert!(union < sum, "{union} vs the sum {sum}");
    let widest = routes.iter().cloned().fold(f64::MIN, f64::max);
    assert!(union > widest, "{union} vs the widest route {widest}");
    assert!((union - 82.93).abs() < 0.01, "{union}");

    // `require` and `any_of` on one criterion is the conjunction of the two, so
    // adding a precondition to the same three routes can only narrow them.
    let gated = percent(&json, "a keepable opener with a route to four mana");
    assert!(gated < union, "{gated} vs {union}");

    // #47's question, answered in the report rather than in a comment: a
    // disjunction adds no query beyond the union of what its branches name, so
    // the grouping the engine enumerates over is the same width it would be
    // without one.
    let queries: Vec<&str> = json["queries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|q| q["query"].as_str().unwrap())
        .collect();
    assert_eq!(
        queries,
        ["t:land", "cat:\"Ramp - One Mana\"", "cat:\"Ramp\""]
    );
}

#[test]
fn a_disjunction_the_two_engines_have_to_agree_about() {
    // The third level the engines are held to each other at, now with a
    // criterion whose answer is a union. A sampler that ignored `any_of` would
    // land on one branch or on nothing, and either is far more than five
    // standard errors from 82.93%.
    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture("simple-ramp.txt"))
        .arg(fixture("any-of.criteria.toml"))
        .arg("--index")
        .arg(fixture("index.jsonl"))
        .arg("--simulate")
        .arg("--trials")
        .arg("200000")
        .arg("--seed")
        .arg("7")
        .output()
        .expect("binary should run");
    let sampled: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let exact: serde_json::Value =
        serde_json::from_slice(&run("any-of.criteria.toml").stdout).unwrap();
    for name in [
        "a route to four mana by turn 3",
        "a keepable opener with a route to four mana",
    ] {
        let (got, want) = (percent(&sampled, name), percent(&exact, name));
        // 200k trials puts one standard error near 0.1 percentage points.
        assert!((got - want).abs() < 0.5, "{name}: sampled {got} vs {want}");
    }
}

#[test]
fn the_verdict_goes_to_stderr() {
    // stdout is JSON only, so a caller piping it through jq cannot lose the
    // verdict. That has burned this project's predecessor.
    let out = run("simple-ramp.criteria.toml");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("PASS: 3 of 3"), "stderr was: {stderr}");
    serde_json::from_slice::<serde_json::Value>(&out.stdout).expect("stdout is pure JSON");
}

#[test]
fn a_missed_threshold_fails_the_run() {
    let out = run("impossible.criteria.toml");
    assert!(
        !out.status.success(),
        "should exit non-zero when an assertion misses"
    );
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["ok"], false);
    assert_eq!(json["failed"], 1);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("FAIL"), "stderr was: {stderr}");
}

#[test]
fn a_ceiling_or_a_range_fails_on_the_end_it_missed() {
    let out = run("bounds.criteria.toml");
    assert!(!out.status.success(), "two assertions miss");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["asserted"], 4, "an at_most alone is an assertion");
    assert_eq!(json["failed"], 2);
    let by_name = |name: &str| {
        json["criteria"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == name)
            .unwrap_or_else(|| panic!("no criterion named {name}"))
            .clone()
    };
    let flooded = by_name("flooded opener (6+ lands)");
    assert_eq!(flooded["pass"], true);
    assert_eq!(flooded["at_most"], 0.15);
    assert!(flooded.get("missed").is_none(), "a pass misses nothing");
    let in_range = by_name("keepable opener, in range");
    assert_eq!(in_range["pass"], true);
    // The same 78.97% as the ramp deck's keepable opener, over a range whose
    // top it clears.
    let over = by_name("keepable opener, too often");
    assert_eq!(over["pass"], false);
    assert_eq!(over["missed"], "at_most");
    assert_eq!(
        by_name("screwed opener, ceiling missed")["missed"],
        "at_most"
    );

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("(needs at most 15.0%)"), "{stderr}");
    assert!(stderr.contains("(needs 70.0% to 85.0%)"), "{stderr}");
    assert!(
        stderr.contains("(needs 40.0% to 60.0%: over it)"),
        "{stderr}"
    );
    assert!(
        stderr.contains("FAIL: 2 of 4 assertions missed"),
        "{stderr}"
    );
}

#[test]
fn a_file_with_no_ceiling_reports_none() {
    // A file that predates `at_most` gets back the JSON it always did: no
    // `at_most` key, and no `missed` on a pass.
    let json: serde_json::Value =
        serde_json::from_slice(&run("simple-ramp.criteria.toml").stdout).unwrap();
    for c in json["criteria"].as_array().unwrap() {
        assert!(c.get("at_most").is_none(), "{c}");
        assert!(c.get("missed").is_none(), "{c}");
    }
    // A missed floor names itself the same way a missed ceiling does.
    let json: serde_json::Value =
        serde_json::from_slice(&run("impossible.criteria.toml").stdout).unwrap();
    assert_eq!(json["criteria"][0]["missed"], "at_least");
}

#[test]
fn an_unparseable_query_names_itself_and_the_question_that_asked_for_it() {
    let out = run("badquery.criteria.toml");
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    // A query that cannot be parsed must say so, never quietly match nothing.
    assert!(stderr.contains("artist"), "stderr was: {stderr}");
    // And which criterion wanted it, which is only knowable because the file
    // hands over its whole query set before anything is grouped.
    assert!(stderr.contains("unsupported"), "stderr was: {stderr}");
}

#[test]
fn a_query_matching_no_cards_is_called_out() {
    // The defining failure mode: a misspelled category parses fine, matches
    // nothing, and yields a confident 0%. It cannot be a parse error, so it has
    // to be visible in the output instead.
    let out = run("typo.criteria.toml");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("matched no cards"),
        "should warn about the empty query, stderr was: {stderr}"
    );
    assert!(stderr.contains("Rmap"), "should name it: {stderr}");

    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let q = json["queries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|q| q["query"].as_str().unwrap().contains("Rmap"))
        .expect("query should be reported");
    assert_eq!(q["cards"], 0);
}

#[test]
fn a_zone_nothing_routes_a_card_into_is_called_out() {
    // The same failure as the empty query, arriving by a different door and
    // harder to spot: the query matches 36 lands, the criterion is well formed,
    // and the answer is still 0.00% for a reason that has nothing to do with
    // the deck. No effect this run loaded routes a card to the graveyard, so
    // every count in it is zero by construction, and a percentage cannot tell
    // the reader that. The pair of this test is
    // `routing_a_card_to_the_graveyard_switches_the_warning_off`, which is the
    // same fixture deck with an effect that does.
    let out = run("graveyard.criteria.toml");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("nothing routes a card to the graveyard"),
        "should warn about the empty graveyard, stderr was: {stderr}"
    );
    assert!(
        stderr.contains("graveyard"),
        "should name the zone: {stderr}"
    );
    assert!(
        stderr.contains("a land in the yard by turn 5"),
        "should name the question that asked: {stderr}"
    );
    assert!(
        stderr.contains("to_graveyard"),
        "should say what would route a card there: {stderr}"
    );
    // The number is still reported. Refusing to print it would hide that the
    // question was asked at all, and the warning is what stops it reading as a
    // measurement.
    assert!(
        stderr.contains("0.00%"),
        "the answer is still an answer: {stderr}"
    );

    // And the same fact machine-readably, alongside the query breakdown it is
    // the sibling of. The query it names matched real cards, so the reader
    // cannot mistake this for the other kind of zero.
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let zones = json["zones"].as_array().expect("zones array");
    let yard = zones
        .iter()
        .find(|z| z["zone"] == "graveyard")
        .expect("the graveyard should be reported");
    assert_eq!(yard["reachable"], false);
    assert_eq!(yard["asked_by"], "a land in the yard by turn 5");
    assert_eq!(json["queries"][0]["cards"], 36);
}

#[test]
fn a_file_that_names_no_zone_is_told_nothing_about_zones() {
    // Discovered from the file: a file that never says `graveyard` never hears
    // about one, and the hand it meant without saying so is reachable and so
    // silent. A warning on every run is a warning nobody reads.
    let out = run("simple-ramp.criteria.toml");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.contains("routes a card to the"),
        "no zone note is owed here: {stderr}"
    );
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let zones = json["zones"].as_array().expect("zones array");
    assert_eq!(zones.len(), 1, "one zone, the implied hand: {zones:?}");
    assert_eq!(zones[0]["zone"], "hand");
    assert_eq!(zones[0]["reachable"], true);
}

#[test]
fn the_query_breakdown_reports_real_match_counts() {
    // 36 Forests and 10 one-mana accelerants, which is checkable by eye against
    // the fixture decklist.
    let out = run("simple-ramp.criteria.toml");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let find = |needle: &str| -> u64 {
        json["queries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|q| q["query"].as_str().unwrap().contains(needle))
            .unwrap_or_else(|| panic!("no query containing {needle}"))["cards"]
            .as_u64()
            .unwrap()
    };
    assert_eq!(find("t:land"), 36);
    assert_eq!(find("Ramp - One Mana"), 10);
}

#[test]
fn sampling_agrees_with_the_exact_engine_end_to_end() {
    // The exact engine is the oracle for the sampled one. If these drift apart,
    // one of them is wrong and the tool cannot say which.
    let exact = run("simple-ramp.criteria.toml");
    let exact: serde_json::Value = serde_json::from_slice(&exact.stdout).unwrap();

    let sampled = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture("simple-ramp.txt"))
        .arg(fixture("simple-ramp.criteria.toml"))
        .arg("--index")
        .arg(fixture("index.jsonl"))
        .args(["--simulate", "--trials", "50000", "--seed", "1"])
        .output()
        .expect("binary should run");
    let sampled: serde_json::Value = serde_json::from_slice(&sampled.stdout).unwrap();

    assert_eq!(exact["method"], "exact");
    assert_eq!(sampled["method"], "sampled");
    assert_eq!(sampled["trials"], 50000);

    for c in sampled["criteria"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let got = c["percent"].as_f64().unwrap();
        let se = c["standard_error"].as_f64().unwrap() * 100.0;
        let want = percent(&exact, name);
        assert!(
            (got - want).abs() < 4.0 * se,
            "{name}: sampled {got} vs exact {want}, {:.2} SE away",
            (got - want).abs() / se
        );
    }
}

#[test]
fn both_engines_read_the_same_zones() {
    // The outermost of the three levels, for zones specifically. `gauntlet_sim` is
    // generic over `Evaluator` and never names a zone, which is either why it
    // cannot disagree with the exact engine or why it would ignore zones
    // silently — and the two look identical until a clause's answer actually
    // moves with the zone it names.
    let go = |args: &[&str]| -> serde_json::Value {
        let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
            .arg("test")
            .arg(fixture("simple-ramp.txt"))
            .arg(fixture("zones.criteria.toml"))
            .arg("--index")
            .arg(fixture("index.jsonl"))
            .args(args)
            .output()
            .expect("binary should run");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        // Both engines owe the reader the same warning about the same zone.
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("nothing routes a card to the graveyard"),
            "the note is about the file, not about which engine read it"
        );
        serde_json::from_slice(&out.stdout).expect("stdout is JSON")
    };
    let exact = go(&[]);
    let sampled = go(&["--simulate", "--trials", "50000", "--seed", "3"]);

    for c in sampled["criteria"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let got = c["percent"].as_f64().unwrap();
        let se = c["standard_error"].as_f64().unwrap() * 100.0;
        let want = percent(&exact, name);
        // Not-greater-than: the graveyard clause is zero in both engines and so
        // has a standard error of exactly zero, which is agreement rather than
        // a failure to agree.
        assert!(
            (got - want).abs() <= 4.0 * se,
            "{name}: sampled {got} vs exact {want}"
        );
    }

    // The hand clause and the library clause are complements of one another
    // across the same 36 lands, so if the subtraction read the wrong total the
    // two would not sum to 100 in either engine.
    for json in [&exact, &sampled] {
        let hand = percent(json, "two lands in hand by turn 3");
        let library = percent(json, "at most three lands drawn by turn 3");
        assert!(hand > 0.0 && hand < 100.0, "not vacuous: {hand}");
        assert!(library > 0.0 && library < 100.0, "not vacuous: {library}");
        assert_eq!(percent(json, "a land in the yard by turn 3"), 0.0);
    }

    // And the mean of what is left in the deck, which is the same 36 lands seen
    // from the other side: 36 minus whatever turn 3 has drawn.
    let mean = |json: &serde_json::Value| -> f64 {
        json["expectations"][0]["mean"].as_f64().expect("a mean")
    };
    assert!((mean(&exact) - mean(&sampled)).abs() < 0.1);
    assert!(
        (mean(&exact) - (36.0 - 9.0 * 36.0 / 99.0)).abs() < 1e-3,
        "exact mean was {}",
        mean(&exact)
    );
}

#[test]
fn a_sampled_run_is_reproducible() {
    let go = |seed: &str| {
        let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
            .arg("test")
            .arg(fixture("simple-ramp.txt"))
            .arg(fixture("simple-ramp.criteria.toml"))
            .arg("--index")
            .arg(fixture("index.jsonl"))
            .args(["--simulate", "--trials", "5000", "--seed", seed])
            .output()
            .expect("binary should run");
        let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        percent(&json, "turn-1 accelerant")
    };
    assert_eq!(go("7"), go("7"), "same seed must deal the same hands");
    assert_ne!(go("7"), go("8"), "different seeds should differ");
}

#[test]
fn only_sampled_runs_carry_error_bars() {
    // An exact answer has no standard error, and claiming one would be a lie.
    let out = run("simple-ramp.criteria.toml");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    for c in json["criteria"].as_array().unwrap() {
        assert!(
            c.get("standard_error").is_none(),
            "exact runs must not report SE"
        );
    }
    assert!(json.get("trials").is_none());
    // No seed dealt this either, and reporting one would imply a run that could
    // have come out differently.
    assert!(json.get("seed").is_none());
}

#[test]
fn both_spellings_of_a_criteria_file_answer_the_same() {
    // TOML says an inline table and an expanded [[criterion.require]] table are
    // the same document. A generator will write one and a person will write the
    // other, and the day those two answer differently is the day a saved file
    // loaded back into a builder quietly changes a deck's numbers.
    let inline = run("two-lands.criteria.toml");
    let expanded = run("two-lands-tables.criteria.toml");
    assert!(inline.status.success(), "the inline form should pass");
    assert!(expanded.status.success(), "the expanded form should pass");

    let inline: serde_json::Value = serde_json::from_slice(&inline.stdout).unwrap();
    let expanded: serde_json::Value = serde_json::from_slice(&expanded.stdout).unwrap();

    let got = percent(&inline, "two lands by turn 2");
    assert!(got > 1.0, "collapsed to {got}%");
    assert_eq!(got, percent(&expanded, "two lands by turn 2"));
    // Not only the headline: the whole answer, queries and all.
    assert_eq!(inline["criteria"], expanded["criteria"]);
    assert_eq!(inline["queries"], expanded["queries"]);
}

#[test]
fn an_answer_does_not_depend_on_an_unrelated_criterion() {
    // The run horizon is the deepest turn any question in the file names, so an
    // informational criterion reaching turn 5 stretches it for everyone. The
    // original symptom was that deleting such a neighbour silently changed
    // another criterion's answer.
    let alone = run("two-lands.criteria.toml");
    let alone: serde_json::Value = serde_json::from_slice(&alone.stdout).unwrap();
    let together = run("two-lands-plus-deep.criteria.toml");
    let together: serde_json::Value = serde_json::from_slice(&together.stdout).unwrap();

    assert_eq!(
        percent(&alone, "two lands by turn 2"),
        percent(&together, "two lands by turn 2"),
        "a criterion's answer must not depend on its neighbours"
    );
}

#[test]
fn an_empty_library_is_refused_rather_than_hanging() {
    // Every line is a commander or outside the deck. This used to spin forever
    // in release and panic on an underflow in debug.
    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture("no-library.txt"))
        .arg(fixture("two-lands.criteria.toml"))
        .arg("--index")
        .arg(fixture("index.jsonl"))
        .output()
        .expect("binary should run");

    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("library is empty"), "stderr was: {stderr}");
}

#[test]
fn asking_for_help_succeeds_and_goes_to_stdout() {
    for args in [vec!["--help"], vec!["test", "--help"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
            .args(&args)
            .output()
            .expect("binary should run");
        assert!(out.status.success(), "{args:?} should exit 0");
        assert!(
            !out.stdout.is_empty(),
            "{args:?} should print help to stdout"
        );
        assert!(out.stderr.is_empty(), "{args:?} should leave stderr clean");
    }
}

#[test]
fn version_and_completions_succeed_and_go_to_stdout() {
    // Both fell through to the usage-error arm: printed to stderr, exit 1.
    for args in [vec!["--version"], vec!["--completions", "bash"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
            .args(&args)
            .output()
            .expect("binary should run");
        assert!(out.status.success(), "{args:?} should exit 0");
        assert!(out.stderr.is_empty(), "{args:?} should leave stderr clean");
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(stdout.contains("gauntlet"), "{args:?} printed: {stdout}");
    }
    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("--version")
        .output()
        .expect("binary should run");
    assert!(
        String::from_utf8_lossy(&out.stdout).contains(env!("CARGO_PKG_VERSION")),
        "--version should name the crate version, not \"unknown\""
    );
}

#[test]
fn there_is_no_json_schema_export_to_pretend_to_do() {
    // `--export-jsonschemas DIR` printed "Wrote JSON Schema files:", wrote
    // nothing because this binary has no config roots, and exited 1. It is a
    // usage error now, and it still writes nothing.
    let dir = std::env::temp_dir().join(format!("gauntlet-schemas-{}", std::process::id()));
    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("--export-jsonschemas")
        .arg(&dir)
        .output()
        .expect("binary should run");
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.contains("Wrote JSON Schema files"),
        "stderr was: {stderr}"
    );
    assert!(
        stderr.contains("export-jsonschemas"),
        "stderr was: {stderr}"
    );
    assert!(!dir.exists());
}

#[test]
fn a_usage_error_fails_and_goes_to_stderr() {
    // figue renders a missing argument as a help request on stdout with exit 0.
    // Both halves of that would break callers here: other tools shell out to
    // this binary and read the exit code, and stdout carries JSON they pipe
    // through jq.
    for args in [
        vec![],
        vec!["test"],
        vec!["bogus"],
        vec!["test", "a", "b", "--nope"],
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
            .args(&args)
            .output()
            .expect("binary should run");
        assert!(!out.status.success(), "{args:?} should exit non-zero");
        assert!(
            out.stdout.is_empty(),
            "{args:?} must not put usage text on stdout"
        );
        assert!(
            !out.stderr.is_empty(),
            "{args:?} should explain itself on stderr"
        );
    }
}

#[test]
fn cards_that_live_outside_the_library_are_not_counted_in_it() {
    // Stickers, attractions, planes and the rest are shuffled into a deck of
    // their own or into none at all. Counting them inflates library_size and so
    // moves every probability in the report.
    let out = run_deck("outside-the-library.txt", "two-lands.criteria.toml");
    assert!(out.status.success());

    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();

    // 40 Forests, two planeswalkers, and the two real cards that apply
    // stickers. Eleven cards across nine listings left.
    assert_eq!(json["library_size"], 44);

    let excluded = json["excluded"].as_array().expect("excluded array");
    assert_eq!(excluded.len(), 9);
    let by_name = |name: &str| {
        excluded
            .iter()
            .find(|e| e["name"] == name)
            .unwrap_or_else(|| panic!("{name} should be reported as excluded"))
    };
    for (name, card_type) in [
        ("Ancestral Hot Dog Minotaur", "Stickers"),
        ("Bumper Cars", "Attraction"),
        ("Academy at Tolaria West", "Plane"),
        ("Chaotic Aether", "Phenomenon"),
        ("All in Good Time", "Scheme"),
        ("Akroma, Angel of Wrath Avatar", "Vanguard"),
        ("Backup Plan", "Conspiracy"),
        ("Tomb of Annihilation", "Dungeon"),
        ("Ajani Steadfast Emblem", "Emblem"),
    ] {
        assert_eq!(by_name(name)["card_type"], card_type);
    }
    assert_eq!(by_name("Bumper Cars")["qty"], 3, "quantities are kept");
}

#[test]
fn a_planeswalker_is_not_a_plane_and_a_sticker_payoff_is_not_a_sticker() {
    // Both halves of the trap this fix had to avoid. "Plane" is a substring of
    // every planeswalker's type line, and "Sticker Package" is the category the
    // real cards that apply stickers live in -- matching it once reported five
    // of them as companions.
    let out = run_deck("outside-the-library.txt", "two-lands.criteria.toml");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();

    for name in [
        "Vivien Reid",
        "Nissa, Who Shakes the World",
        "Park Bleater",
        "Ticketomaton",
    ] {
        assert!(
            !json["excluded"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["name"] == name),
            "{name} belongs in the library"
        );
    }
}

#[test]
fn an_exclusion_says_how_many_left_and_why() {
    // A silent exclusion is the same failure as a query that matches nothing: a
    // confident number nobody can question. Whoever watches their list shrink
    // gets the count, the names and the type that did it.
    let out = run_deck("outside-the-library.txt", "two-lands.criteria.toml");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("11 cards never in the library"),
        "stderr was: {stderr}"
    );
    assert!(
        stderr.contains("3x Bumper Cars (Attraction)"),
        "stderr was: {stderr}"
    );
    serde_json::from_slice::<serde_json::Value>(&out.stdout).expect("stdout is pure JSON");
}

#[test]
fn a_run_says_what_produced_it() {
    // A percentage on its own cannot explain why it differs from yesterday's:
    // the deck, the criteria, the index and the tool all move it and all four
    // look identical in the output. So the run names its inputs.
    let out = run("simple-ramp.criteria.toml");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let p = &json["provenance"];

    assert_eq!(p["tool_version"], env!("CARGO_PKG_VERSION"));
    for field in ["deck_sha256", "criteria_sha256"] {
        let hash = p[field].as_str().unwrap_or_else(|| panic!("no {field}"));
        assert_eq!(hash.len(), 64, "{field} should be a sha256: {hash}");
        assert!(hash.chars().all(|c| c.is_ascii_hexdigit()), "{field}");
    }
}

#[test]
fn the_same_inputs_hash_the_same_way() {
    // Worth nothing as an identifier if it moves on its own, which would make
    // every comparison report a change nobody made.
    let first = run("simple-ramp.criteria.toml");
    let second = run("simple-ramp.criteria.toml");
    let first: serde_json::Value = serde_json::from_slice(&first.stdout).unwrap();
    let second: serde_json::Value = serde_json::from_slice(&second.stdout).unwrap();
    assert_eq!(first["provenance"], second["provenance"]);
}

#[test]
fn editing_the_criteria_moves_only_the_criteria_hash() {
    // The whole point of hashing the two files separately: "your criteria
    // changed" and "your deck changed" are different diagnoses, and a single
    // hash over both could not tell them apart.
    let a = run("simple-ramp.criteria.toml");
    let b = run("two-lands-tables.criteria.toml");
    let a: serde_json::Value = serde_json::from_slice(&a.stdout).unwrap();
    let b: serde_json::Value = serde_json::from_slice(&b.stdout).unwrap();

    assert_ne!(
        a["provenance"]["criteria_sha256"], b["provenance"]["criteria_sha256"],
        "a different criteria file must hash differently"
    );
    assert_eq!(
        a["provenance"]["deck_sha256"], b["provenance"]["deck_sha256"],
        "the deck did not change, so its hash must not"
    );
}

#[test]
fn an_index_with_no_date_reports_the_date_as_unknown() {
    // The fixture index is a hand-written subset with no `updated_at`, as any
    // index built before the field existed is. Null says nobody knows; omitting
    // the key would read as a tool that forgot to look, and filling it in with
    // today would be evidence for a claim nothing supports.
    let out = run("simple-ramp.criteria.toml");
    assert!(out.status.success(), "a dateless index must still run");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let date = json["provenance"]
        .get("index_updated_at")
        .expect("the date must be reported even when it is unknown");
    assert!(date.is_null(), "expected null, got {date}");
}

#[test]
fn a_sampled_run_reports_the_seed_that_dealt_it() {
    // Trials without a seed does not identify the hands, so quoting a sampled
    // figure from it cannot be checked by anyone who wants to repeat the run.
    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture("simple-ramp.txt"))
        .arg(fixture("simple-ramp.criteria.toml"))
        .arg("--index")
        .arg(fixture("index.jsonl"))
        .args(["--simulate", "--trials", "5000", "--seed", "9"])
        .output()
        .expect("binary should run");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["seed"], 9);
}

// --- Expectations ---------------------------------------------------------

/// The expectation named `name`, as the report emitted it.
fn expectation<'a>(json: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
    json["expectations"]
        .as_array()
        .expect("every report carries an expectations array")
        .iter()
        .find(|e| e["name"] == name)
        .unwrap_or_else(|| panic!("no expectation named {name}"))
}

#[test]
fn an_expectation_reports_the_closed_form_mean_end_to_end() {
    // 36 lands in a 99-card library, opening seven. The mean of a hypergeometric
    // is draws * successes / population, which is 2.545454..., and it is the
    // constant this project's predecessor put in its shuffler acceptance test.
    // Nothing between the decklist and this number goes near that arithmetic.
    let out = run("simple-ramp.criteria.toml");
    assert!(out.status.success());
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();

    let lands = expectation(&json, "lands in opener");
    assert_eq!(lands["mean"], 2.5455);

    // And the distribution behind it, which is the half a mean cannot show:
    // 3.7% of opening hands have no land at all.
    let d: Vec<f64> = lands["distribution"]
        .as_array()
        .expect("a distribution array")
        .iter()
        .map(|p| p.as_f64().unwrap())
        .collect();
    assert_eq!(d.len(), 8, "seven cards drawn, so values 0 through 7");
    assert!(
        (d.iter().sum::<f64>() - 1.0).abs() < 1e-5,
        "summed to {:?}",
        d.iter().sum::<f64>()
    );
    assert!((d[0] - 0.037165).abs() < 1e-6, "P(no lands) was {}", d[0]);
    // The mean the report prints is the mean of the buckets it prints beside it.
    let from_buckets: f64 = d.iter().enumerate().map(|(k, p)| k as f64 * p).sum();
    assert!((from_buckets - 2.5455).abs() < 1e-4, "{from_buckets}");
}

#[test]
fn expectations_do_not_disturb_the_criteria_contract() {
    // The `criteria` array is a contract several things already read by that
    // name and that shape, including the provenance comparison. Expectations
    // arrive alongside it rather than inside it.
    let out = run("simple-ramp.criteria.toml");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();

    assert_eq!(json["criteria"].as_array().unwrap().len(), 4);
    assert!((percent(&json, "keepable opener (2-5 lands)") - 78.97).abs() < 0.01);
    for c in json["criteria"].as_array().unwrap() {
        assert!(c.get("mean").is_none(), "a criterion has no mean");
    }
    // An expectation cannot fail, so it cannot move the verdict either.
    assert_eq!(json["asserted"], 3);
    assert_eq!(json["failed"], 0);
    assert_eq!(json["ok"], true);
    for e in json["expectations"].as_array().unwrap() {
        assert!(
            e.get("at_least").is_none(),
            "expectations have no threshold"
        );
        assert!(e.get("pass").is_none(), "and so no verdict");
    }
}

#[test]
fn the_human_report_shows_the_mean_and_the_shape() {
    // "2.55 lands on average" hides whether you are flooding or screwing, so the
    // histogram is printed under it rather than left in the JSON.
    let out = run("simple-ramp.criteria.toml");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("lands in opener"), "stderr was: {stderr}");
    assert!(stderr.contains("mean 2.55"), "stderr was: {stderr}");
    assert!(stderr.contains("0: 3.7%"), "stderr was: {stderr}");
    assert!(stderr.contains("2: 29.7%"), "stderr was: {stderr}");
    // And none of it lands on the stdout a caller pipes through jq.
    serde_json::from_slice::<serde_json::Value>(&out.stdout).expect("stdout is pure JSON");
}

#[test]
fn sampled_expectations_agree_with_the_exact_engine_end_to_end() {
    // The third level at which the two engines are held to each other, now for
    // the second kind of answer. A sampled mean without its error bar is how a
    // 2.54 and a 2.55 get mistaken for a disagreement, so the report carries one.
    let exact = run("simple-ramp.criteria.toml");
    let exact: serde_json::Value = serde_json::from_slice(&exact.stdout).unwrap();

    let sampled = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture("simple-ramp.txt"))
        .arg(fixture("simple-ramp.criteria.toml"))
        .arg("--index")
        .arg(fixture("index.jsonl"))
        .args(["--simulate", "--trials", "50000", "--seed", "1"])
        .output()
        .expect("binary should run");
    let sampled: serde_json::Value = serde_json::from_slice(&sampled.stdout).unwrap();

    for e in sampled["expectations"].as_array().unwrap() {
        let name = e["name"].as_str().unwrap();
        let got = e["mean"].as_f64().unwrap();
        let se = e["standard_error"]
            .as_f64()
            .expect("a sampled mean carries one");
        let want = expectation(&exact, name)["mean"].as_f64().unwrap();
        assert!(
            (got - want).abs() < 4.0 * se,
            "{name}: sampled {got} vs exact {want}, {:.2} SE away",
            (got - want).abs() / se
        );

        // Bucket for bucket too: a mean can be right while the shape is wrong.
        let want_d = expectation(&exact, name)["distribution"]
            .as_array()
            .unwrap();
        let got_d = e["distribution"].as_array().unwrap();
        for (k, w) in want_d.iter().enumerate() {
            let w = w.as_f64().unwrap();
            let g = got_d.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
            assert!(
                (g - w).abs() < 4.0 * (g * (1.0 - g) / 50_000.0).sqrt() + 3.0 / 50_000.0,
                "{name}, P(exactly {k}): sampled {g} vs exact {w}"
            );
        }
    }
}

#[test]
fn only_sampled_expectations_carry_error_bars() {
    // An exact distribution has no sampling error, and quoting one would be a
    // lie about how the number was produced.
    let out = run("simple-ramp.criteria.toml");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    for e in json["expectations"].as_array().unwrap() {
        assert!(
            e.get("standard_error").is_none(),
            "exact runs must not report SE"
        );
    }
}

/// A file that would have answered rather than complained.
///
/// Each of these is a criteria file that parses as TOML and asks a question
/// with no honest answer. Left alone they produce a plausible percentage, which
/// is the failure this whole tool is about, so each one has to refuse by name:
/// the file it was in, the question that was wrong, and what was wrong with it.
#[test]
fn a_criteria_file_that_asks_nothing_refuses_by_name() {
    for (file, expected) in [
        // An empty conjunction holds on every hand, so this would report 100%.
        (
            "no-clauses.criteria.toml",
            ["nothing at all", "require"].as_slice(),
        ),
        // A clause naming a turn and a query and asking nothing of them.
        (
            "no-bounds.criteria.toml",
            ["lands in opener", "min", "max"].as_slice(),
        ),
        // The JavaScript spelling of the threshold. Silently dropping it would
        // turn an assertion into a number that cannot fail.
        (
            "unknown-key.criteria.toml",
            ["atLeast", "at_least"].as_slice(),
        ),
        // A battlefield question about something that has to be cast.
        // Approximating it with "drawn" would report a hand count under a
        // battlefield question. Lands are answerable; this is not.
        (
            "battlefield-spell.criteria.toml",
            ["battlefield", "cast", "issues/10", "Llanowar Elves"].as_slice(),
        ),
        // Two questions in one clause, which would have to answer one of them
        // silently.
        (
            "cast-and-count.criteria.toml",
            ["query", "can_cast", "are different questions"].as_slice(),
        ),
        // A symbol the gate cannot pay. Read as zero, an X-spell is castable on
        // turn one.
        ("bad-cost.criteria.toml", ["{X}", "an X spell"].as_slice()),
    ] {
        let out = run(file);
        assert!(!out.status.success(), "{file} should fail the run");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains(file), "{file} must name itself: {stderr}");
        for needle in expected {
            assert!(
                stderr.contains(needle),
                "{file} should mention {needle:?}: {stderr}"
            );
        }
    }
}

/// `sync` builds the index this tool reads, from a bulk file rather than from
/// the network — so CI proves the whole path without depending on Scryfall
/// being up, which would make a test's answer a fact about reachability.
#[test]
fn sync_builds_an_index_from_a_bulk_file() {
    let dir = std::env::temp_dir().join(format!("pe-sync-{}", std::process::id()));
    let index = dir.join("index.jsonl");
    let _ = std::fs::remove_dir_all(&dir);

    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("sync")
        .arg("--index")
        .arg(&index)
        .arg("--from")
        .arg(fixture("bulk-sample.jsonl"))
        .output()
        .expect("binary should run");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "sync should succeed: {stderr}");

    // Every record is accounted for, by name rather than as a bare total.
    assert!(stderr.contains("read 15 records"), "{stderr}");
    assert!(stderr.contains("skipped 3"), "{stderr}");
    assert!(stderr.contains("kept 12 cards"), "{stderr}");

    let text = std::fs::read_to_string(&index).expect("index written");
    let (header, body) = text.split_once('\n').expect("a header line and a body");

    // Issue #38 end to end: the token must not have won the name.
    let elves: serde_json::Value =
        serde_json::from_str(entry(body, "llanowar elves")).expect("the entry is JSON");
    assert_eq!(elves["cmc"], 1.0, "the card, not the mana value 0 token");
    assert_eq!(elves["type_line"], "Creature — Elf Druid");
    assert_eq!(elves["produces"][0], "G");

    // The header says which shape the file was written in, so a later run can
    // tell a fresh index from one that predates the fields it reads — and how
    // many cards should follow, so a truncated file is caught rather than read
    // as a smaller card pool.
    let header: serde_json::Value = serde_json::from_str(header).expect("header is JSON");
    // Against the constant rather than a literal: this asserts that sync writes
    // the shape this build reads, which is the thing that matters. A literal
    // here only ever asserts that nobody bumped the number.
    assert_eq!(header["schema"], chip_scryfall::index::SCHEMA);
    assert_eq!(header["cards"], 12);
    // Built with --from, which reads a bulk file and so cannot fetch tags.
    // The header must not claim any: an index that looked tagged but was not
    // would answer otag: with a confident nothing.
    assert!(header.get("tags").is_none(), "a --from sync claims no tags");
    // And it says so at the time, with what it costs. The documented offline
    // route quietly building an index that switches the effect library off is
    // half of #50.
    assert!(stderr.contains("skipping oracle tags"), "{stderr}");
    assert!(stderr.contains("This index will carry none"), "{stderr}");
    assert!(stderr.contains("effect library"), "{stderr}");
    assert_eq!(body.lines().count(), 12);

    let _ = std::fs::remove_dir_all(&dir);
}

/// A second sync over the same path leaves a readable index rather than a
/// half-written one — the write goes to a neighbour and is renamed over.
#[test]
fn sync_replaces_an_existing_index_without_leaving_debris() {
    let dir = std::env::temp_dir().join(format!("pe-resync-{}", std::process::id()));
    let index = dir.join("index.jsonl");
    let _ = std::fs::remove_dir_all(&dir);

    for _ in 0..2 {
        let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
            .arg("sync")
            .arg("--index")
            .arg(&index)
            .arg("--from")
            .arg(fixture("bulk-sample.jsonl"))
            .output()
            .expect("binary should run");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    assert!(index.exists());
    assert!(
        !dir.join("index.jsonl.partial").exists(),
        "the temporary file should have been renamed away"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// An index built before a field existed answers every query that reads it with
/// nothing, which reads exactly like a deck that has none of that thing. That
/// is this project's defining failure mode aimed at its own cache, so the run
/// says which one you might be looking at.
#[test]
fn an_index_that_predates_the_fields_says_so() {
    let out = run("simple-ramp.criteria.toml");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("built before some of the fields"),
        "the checked-in fixture index has no schema, so it is stale: {stderr}"
    );
    assert!(stderr.contains("gauntlet sync"), "{stderr}");
    // And it still answers, because a stale index is not a reason to refuse.
    assert!(out.status.success(), "{stderr}");
}

/// The whole path, from Scryfall's bytes to a probability: build an index out
/// of real bulk records, then answer questions that only the fields that index
/// carries can answer. Everything above this runs against a checked-in index,
/// so without this the two halves are only ever tested apart.
#[test]
fn sync_then_test_answers_questions_the_old_index_could_not() {
    let dir = std::env::temp_dir().join(format!("pe-e2e-{}", std::process::id()));
    let index = dir.join("index.jsonl");
    let _ = std::fs::remove_dir_all(&dir);

    let sync = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("sync")
        .arg("--index")
        .arg(&index)
        .arg("--from")
        .arg(fixture("simple-ramp.bulk.jsonl"))
        .output()
        .expect("binary should run");
    assert!(
        sync.status.success(),
        "{}",
        String::from_utf8_lossy(&sync.stderr)
    );

    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture("simple-ramp.txt"))
        .arg(fixture("produces.criteria.toml"))
        .arg("--index")
        .arg(&index)
        .output()
        .expect("binary should run");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");

    // A freshly built index is not stale, so the warning must be absent.
    assert!(
        !stderr.contains("built before some of the fields"),
        "an index this tool just built should not be called stale: {stderr}"
    );
    // And no query matched nothing, which is the failure these keys exist to
    // avoid rather than to cause.
    assert!(
        !stderr.contains("matched no cards"),
        "the new keys should match real cards: {stderr}"
    );

    let json: serde_json::Value = serde_json::from_slice(&out.stdout).expect("stdout is JSON");
    let counted = |query: &str| -> u64 {
        json["queries"]
            .as_array()
            .expect("queries array")
            .iter()
            .find(|q| q["query"] == query)
            .unwrap_or_else(|| panic!("no query {query}"))["cards"]
            .as_u64()
            .expect("a count")
    };

    // 36 lands plus the accelerants; the exact figure is the deck's, and what
    // matters is that it is neither zero nor everything.
    let green_sources = counted("produces:g");
    assert!(
        (40..=60).contains(&green_sources),
        "produces:g found {green_sources} of a 99 card deck"
    );
    assert!(percent(&json, "green source in opener") > 90.0);

    let _ = std::fs::remove_dir_all(&dir);
}

/// A query error has to arrive with its cause attached. The message that names
/// the offending term and lists what would have been accepted is the entire
/// value of refusing rather than matching nothing — and it travels through a
/// generic error whose Display shows only its outermost layer, so it is easy to
/// lose and impossible to notice from inside the parser's own tests.
#[test]
fn a_refused_query_says_what_it_would_have_accepted() {
    let out = run("bad-query.criteria.toml");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "{stderr}");
    assert!(stderr.contains("is:tapland"), "names the query: {stderr}");
    assert!(stderr.contains("tapland"), "names the term: {stderr}");
    assert!(
        stderr.contains("phyrexian"),
        "lists the properties it does support: {stderr}"
    );
}

// --- The effect library ---------------------------------------------------

fn run_loam(criteria: &str) -> std::process::Output {
    run_with("loam.txt", criteria, "loam-index.jsonl")
}

fn run_with(deck: &str, criteria: &str, index: &str) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture(deck))
        .arg(fixture(criteria))
        .arg("--index")
        .arg(fixture(index))
        .output()
        .expect("binary should run")
}

#[test]
fn the_three_ways_an_otag_question_comes_back_empty_are_three_different_answers() {
    // #50. All three produce no cards, and only one of them is a fact about the
    // deck. Asserted together because the point is that they are told apart:
    // any two of these collapsing into one message is the confident zero this
    // tool exists to prevent, and it is only visible side by side.

    // One: the index carries tags, and not this one. Refused by name, with what
    // it does carry, because the fix is a spelling or a sync rather than a
    // different deck.
    let unfetched = run_with(
        "loam.txt",
        "unfetched-tag.criteria.toml",
        "loam-index.jsonl",
    );
    let stderr = String::from_utf8_lossy(&unfetched.stderr);
    assert!(!unfetched.status.success(), "{stderr}");
    assert!(stderr.contains("does not carry otag:mill"), "{stderr}");
    assert!(
        stderr.contains("scry, surveil, tapland"),
        "it says what it does carry: {stderr}"
    );
    assert!(
        unfetched.stdout.is_empty(),
        "and produces no JSON that could be read as an answer"
    );

    // Two: the index carries no tags at all, which no spelling fixes and which
    // the header states plainly. The criterion that asked is named, and so is
    // the command that fixes it.
    let tagless = run("otag.criteria.toml");
    let stderr = String::from_utf8_lossy(&tagless.stderr);
    assert!(!tagless.status.success(), "{stderr}");
    assert!(stderr.contains("carries no oracle tags at all"), "{stderr}");
    assert!(stderr.contains("surveil lands in the opener"), "{stderr}");
    assert!(stderr.contains("gauntlet sync"), "{stderr}");
    assert!(tagless.stdout.is_empty());

    // Three: the tag is carried, and no card in this deck is in it. The only
    // one of the three that is an answer, and it gets the note every query
    // matching nothing gets.
    let empty = run_with("loam.txt", "empty-tag.criteria.toml", "loam-index.jsonl");
    let stderr = String::from_utf8_lossy(&empty.stderr);
    assert!(empty.status.success(), "{stderr}");
    assert!(
        stderr.contains("note: query \"otag:scry\" matched no cards in this deck"),
        "{stderr}"
    );
    let json: serde_json::Value = serde_json::from_slice(&empty.stdout).unwrap();
    assert_eq!(json["queries"][0]["cards"], 0);
}

#[test]
fn a_keyword_no_card_in_the_index_has_is_refused_rather_than_counted() {
    // #53. The precedent the otag refusal above was built on, and it had no
    // caller: `kw:flyign` parsed, matched nothing, and reported 0.00% with the
    // same note a real keyword nobody plays would get. Same three cases, same
    // seam, one difference — an index silent about keywords refuses nothing,
    // because keywords are derived from the cards rather than fetched.

    // One: the index lists its keywords, and this is not one of them. Refused
    // by name, before anything is enumerated, with no JSON to read as an answer.
    let typo = run_with("loam.txt", "kw-typo.criteria.toml", "loam-index.jsonl");
    let stderr = String::from_utf8_lossy(&typo.stderr);
    assert!(!typo.status.success(), "{stderr}");
    assert!(stderr.contains("kw:flyign"), "names the keyword: {stderr}");
    assert!(
        stderr.contains("a typoed keyword"),
        "and the criterion that asked: {stderr}"
    );
    assert!(stderr.contains("gauntlet sync"), "{stderr}");
    assert!(
        typo.stdout.is_empty(),
        "and produces no JSON that could be read as an answer"
    );

    // Two: the keyword is real and in the pool. Answered, with no note.
    let real = run_with("loam.txt", "kw-real.criteria.toml", "loam-index.jsonl");
    let stderr = String::from_utf8_lossy(&real.stderr);
    assert!(real.status.success(), "{stderr}");
    assert!(!stderr.contains("kw:dredge"), "not refused: {stderr}");
    let json: serde_json::Value = serde_json::from_slice(&real.stdout).unwrap();
    assert_eq!(json["queries"][0]["cards"], 4);

    // Three: the index never wrote a keyword list down, so it knows nothing
    // about keywords and says nothing about this one. Refusing here would fail
    // a correct query over a gap in the file rather than a gap in the deck.
    let unlisted = run("kw-unlisted.criteria.toml");
    let stderr = String::from_utf8_lossy(&unlisted.stderr);
    assert!(unlisted.status.success(), "{stderr}");
    assert!(!stderr.contains("kw:flying"), "not refused: {stderr}");
    let json: serde_json::Value = serde_json::from_slice(&unlisted.stdout).unwrap();
    assert_eq!(
        json["queries"][0]["cards"], 1,
        "and the keyword still matches: Birds of Paradise"
    );
}

#[test]
fn the_autoloading_library_does_not_move_the_known_numbers() {
    // The regression anchor for the whole feature. The standard library loads
    // on every run without anybody asking, so the first thing it has to prove
    // is that it changed nothing: same four percentages, same two means.
    let out = run("simple-ramp.criteria.toml");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!((percent(&json, "keepable opener (2-5 lands)") - 78.97).abs() < 0.01);
    assert!((percent(&json, "turn-1 accelerant") - 51.04).abs() < 0.01);
    assert!((percent(&json, "commander on turn 2") - 44.29).abs() < 0.01);
    assert!((percent(&json, "any ramp by turn 3") - 94.39).abs() < 0.01);
    let means: Vec<f64> = json["expectations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["mean"].as_f64().unwrap())
        .collect();
    assert_eq!(means, vec![2.5455, 2.3636]);

    // And nothing applied, so nothing is claimed. An entry that matched no card
    // said nothing about this deck and does not get to appear as though it did.
    assert_eq!(json["effects"].as_array().unwrap().len(), 0);
}

#[test]
fn a_standard_library_entry_matching_nothing_is_silent_when_the_index_could_have_answered() {
    // The contrast with `a_query_matching_no_cards_is_called_out`. A query in
    // the user's file matching nothing is a typo worth shouting about; a
    // standard library entry matching nothing is most decks, and a note about
    // it on every run is noise about a question nobody asked.
    //
    // This index carries scry, and this deck has no scry land -- so the silence
    // is granted over a question that was genuinely asked and genuinely
    // answered, which is the only case it was ever meant to cover (#50).
    let out = run_with(
        "surveil-tiny.txt",
        "two-lands.criteria.toml",
        "loam-index.jsonl",
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.contains("otag:scry"),
        "the library should not narrate itself: {stderr}"
    );
    assert!(!stderr.contains("carries no oracle tags"), "{stderr}");
    // And the run is live rather than inert: the surveil entry in the same
    // library did match, so the silence above is about that entry and not about
    // an effect library that never ran.
    assert!(stderr.contains("otag:surveil"), "{stderr}");
}

#[test]
fn a_standard_library_entry_that_a_tagless_index_silenced_says_so() {
    // The other half of #50, and the reason the silence above had to become
    // conditional. The standard library is keyed entirely on `otag:`, so
    // against an index carrying no tags it matches nothing, applies nothing and
    // reports `"effects": []` -- a whole autoloading feature switched off, by a
    // fact about the index rather than about the deck, saying nothing.
    let out = run("simple-ramp.criteria.toml");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("this index carries no oracle tags"),
        "{stderr}"
    );
    assert!(stderr.contains("\"t:land otag:surveil\""), "{stderr}");
    assert!(stderr.contains("\"t:land otag:scry\""), "{stderr}");
    assert!(stderr.contains("gauntlet sync"), "{stderr}");
    // It is a note and not a refusal: nobody asked for these entries, and the
    // questions this file does ask are answerable without them.
    assert!(out.status.success(), "{stderr}");
}

#[test]
fn a_hand_written_effect_matching_nothing_is_called_out() {
    // And the other side of that contrast: an effect the user wrote themselves
    // that picks out no card is the same confident-zero failure as a query that
    // does, so it gets the same note.
    let out = run("unmatched-effect.criteria.toml");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("effect \"name:\\\"Undercity Sewers\\\"\" matched no cards"),
        "stderr was: {stderr}"
    );
}

#[test]
fn routing_is_exact_on_a_deck_small_enough_to_check_by_hand() {
    // Ten cards, one surveil land, one Loam, turn 2 on the play. Worked out on
    // paper from the shuffled positions:
    //
    //   binned  = P(Sewers in 1-7, Loam at 8) + P(Sewers at 8, Loam at 9)
    //           = (1/10)(7/9) + (1/10)(1/9) = 8/90
    //   in hand = P(Loam in 1-8) - P(Loam at 8, Sewers in 1-7)
    //           = 8/10 - 7/90 = 65/90
    //   library = the rest, 17/90
    //
    // The second binning term is the one a naive model misses: the Sewers drawn
    // on turn 2 is played on turn 2, and it surveils the card behind it.
    let out = run_with(
        "surveil-tiny.txt",
        "surveil-tiny.criteria.toml",
        "loam-index.jsonl",
    );
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let binned = percent(&json, "loam binned by turn 2");
    let hand = percent(&json, "loam in hand by turn 2");
    let library = percent(&json, "loam still in the library by turn 2");
    assert!((binned - 800.0 / 90.0).abs() < 0.01, "binned was {binned}");
    assert!((hand - 6500.0 / 90.0).abs() < 0.01, "in hand was {hand}");
    assert!(
        (library - 1700.0 / 90.0).abs() < 0.01,
        "library was {library}"
    );
    // One Loam, three zones, so they partition it. A routing bug that dropped a
    // card or counted it twice would break this without breaking any one of the
    // three above on its own.
    assert!(
        (binned + hand + library - 100.0).abs() < 1e-6,
        "{binned} + {hand} + {library}"
    );
}

#[test]
fn a_surveil_land_puts_loam_in_the_yard() {
    // HANDS.md hand 9, the Life from the Loam north star: the surveil fires on
    // the land drop, the Loam on top is binned, and the graveyard is a zone the
    // criterion can ask about. This number was 0.00% by construction until
    // routing existed.
    let out = run_loam("loam-yard.criteria.toml");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let yard = percent(&json, "loam in the yard by turn 5");
    assert!(yard > 0.0, "the yard should be reachable now: {yard}");
    assert!(yard < 100.0, "and it is not a certainty either: {yard}");
}

#[test]
fn routing_a_card_to_the_graveyard_switches_the_warning_off() {
    // The pair of `a_zone_nothing_routes_a_card_into_is_called_out`. A warning
    // that keeps firing once the thing it warns about is fixed is a permanent
    // false alarm, and one that never fires is a lie waiting to happen -- so
    // both directions are asserted, against the same zone in the same run.
    let routed = run_loam("loam-yard.criteria.toml");
    let stderr = String::from_utf8_lossy(&routed.stderr);
    assert!(
        !stderr.contains("nothing routes a card to the graveyard"),
        "an effect routes one there now: {stderr}"
    );
    let json: serde_json::Value = serde_json::from_slice(&routed.stdout).unwrap();
    let yard = json["zones"]
        .as_array()
        .unwrap()
        .iter()
        .find(|z| z["zone"] == "graveyard")
        .expect("the graveyard is asked about");
    assert_eq!(yard["reachable"], true);

    // The same deck and the same card with no destination declared: the look
    // still happens and every card it sees stays on top, so the graveyard is
    // unreachable again and says so.
    let unrouted = run_loam("loam-hand.criteria.toml");
    let stderr = String::from_utf8_lossy(&unrouted.stderr);
    assert!(
        stderr.contains("nothing routes a card to the graveyard"),
        "nothing routes one here: {stderr}"
    );
    let json: serde_json::Value = serde_json::from_slice(&unrouted.stdout).unwrap();
    let yard = json["zones"]
        .as_array()
        .unwrap()
        .iter()
        .find(|z| z["zone"] == "graveyard")
        .expect("the graveyard is asked about");
    assert_eq!(yard["reachable"], false);
}

#[test]
fn the_same_card_routed_the_other_way_keeps_loam_in_hand() {
    // HANDS.md hand 10. Same deck, same surveil land, opposite routing, and the
    // answer moves -- which is the whole argument for routing being part of the
    // question rather than part of the card.
    //
    // The unrouted run is also the control: with every looked-at card left on
    // top, nothing has changed about which cards arrive when, so it has to
    // reproduce the closed form exactly. Eleven cards seen of sixty, four Loam.
    let kept: serde_json::Value =
        serde_json::from_slice(&run_loam("loam-hand.criteria.toml").stdout).unwrap();
    let binned: serde_json::Value =
        serde_json::from_slice(&run_loam("loam-yard.criteria.toml").stdout).unwrap();

    let closed = (1.0 - chip_stats::pmf(60, 4, 11, 0)) * 100.0;
    let in_hand = percent(&kept, "loam in hand by turn 5");
    assert!(
        (in_hand - closed).abs() < 0.01,
        "a look that routes nothing must move nothing: {in_hand} vs {closed}"
    );
    assert!(
        percent(&binned, "loam in hand by turn 5") < in_hand,
        "a Loam in the yard is a Loam not in hand"
    );
    assert_eq!(percent(&kept, "loam in the yard by turn 5"), 0.0);
}

#[test]
fn both_engines_apply_effects_identically() {
    // The third place the two engines are held to each other, now for routing.
    // `gauntlet_sim` is generic over `Evaluator` and never mentions an effect, which
    // is either why it cannot disagree or why it would ignore effects silently
    // -- and only a clause whose answer *moves* with the feature tells those
    // apart. The graveyard clause here is 4.9%, not 0%, so a sampler that
    // ignored routing would miss by every point of it.
    let exact: serde_json::Value =
        serde_json::from_slice(&run_loam("loam-yard.criteria.toml").stdout).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture("loam.txt"))
        .arg(fixture("loam-yard.criteria.toml"))
        .arg("--index")
        .arg(fixture("loam-index.jsonl"))
        .args(["--simulate", "--trials", "200000", "--seed", "5"])
        .output()
        .expect("binary should run");
    let sampled: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();

    for c in sampled["criteria"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let got = c["percent"].as_f64().unwrap();
        let se = c["standard_error"].as_f64().unwrap() * 100.0;
        let want = percent(&exact, name);
        assert!(se > 0.0, "{name} is vacuous in the sampler");
        assert!(
            (got - want).abs() < 4.0 * se,
            "{name}: sampled {got} vs exact {want}, {:.2} SE away",
            (got - want).abs() / se
        );
    }
    // And the distribution of how many got binned, bucket for bucket.
    let want = exact["expectations"][0]["mean"].as_f64().unwrap();
    let got = sampled["expectations"][0]["mean"].as_f64().unwrap();
    let se = sampled["expectations"][0]["standard_error"]
        .as_f64()
        .unwrap();
    assert!(want > 0.0, "a mean of zero would prove nothing");
    assert!(
        (got - want).abs() < 4.0 * se,
        "sampled {got} vs exact {want}"
    );
}

#[test]
fn the_run_says_which_effect_applied_to_which_card() {
    // The condition attached to last-wins. Assuming the library is true is a
    // reasonable stance; assuming it is true with no way to see what it did is
    // not, because the first question about a surprising number is what the
    // tool thought the cards do.
    let out = run_loam("loam-yard.criteria.toml");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let effects = json["effects"].as_array().unwrap();
    assert_eq!(effects.len(), 1, "{effects:?}");
    assert_eq!(effects[0]["match"], "t:land otag:surveil");
    assert_eq!(effects[0]["look"], 1);
    assert_eq!(effects[0]["on"], "landdrop");
    assert_eq!(effects[0]["cards"][0], "Undercity Sewers");
    assert_eq!(effects[0]["copies"], 4);
    assert_eq!(effects[0]["live"], true);
    // And in front of a human, because the library autoloads: nobody asked for
    // this effect, so the run mentions it unprompted.
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("Undercity Sewers") && stderr.contains("look 1"),
        "stderr was: {stderr}"
    );
}

#[test]
fn a_users_effect_overrides_the_standard_library_for_the_cards_it_names() {
    // Last-wins, per card. The standard library declares `t:land otag:surveil`
    // with no destination; the file declares the same query with one. Both
    // match Undercity Sewers, one entry reports it, and the destination is the
    // later one -- so overriding the library needs no override syntax to exist.
    let out = run_loam("loam-yard.criteria.toml");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let effects = json["effects"].as_array().unwrap();
    assert_eq!(
        effects.len(),
        1,
        "stacked instead of overriding: {effects:?}"
    );
    assert_eq!(effects[0]["to_graveyard"], "name:\"Life from the Loam\"");
    assert!(
        effects[0]["source"].as_str().unwrap().contains("loam-yard"),
        "the later declaration wins: {effects:?}"
    );
    // And it looks one card, not two. Stacking would be a confidently wrong
    // number of exactly the shape this project exists to prevent.
    assert_eq!(effects[0]["look"], 1);
}

#[test]
fn a_look_on_a_cast_is_refused_by_name() {
    // `on = "cast"` now fires — the budget knows which spells a turn paid for
    // — and the refusal has narrowed to the half that is still true. A *look*
    // on a cast is a replacement draw, which costs an enumeration checkpoint a
    // turn; a *fetch* on a cast is a subtraction, and that is what ships. So
    // the refusal names the draw, the issue that measures it, and the key that
    // does work.
    let out = run("cast-effect.criteria.toml");
    assert!(!out.status.success(), "should refuse");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("\"cast\""), "should name it: {stderr}");
    assert!(
        stderr.contains("replacement draw"),
        "should say what it is actually missing: {stderr}"
    );
    assert!(
        stderr.contains("issues/57"),
        "should say what it is waiting for: {stderr}"
    );
    assert!(
        stderr.contains("fetch"),
        "should name the half that does work: {stderr}"
    );
}

#[test]
fn the_effect_library_is_named_in_the_provenance() {
    // An input that moves the numbers and that nobody edited. Without it, a
    // percentage that changed because the shipped library changed is
    // indistinguishable from one that changed because the deck did.
    let out = run("simple-ramp.criteria.toml");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let hash = json["provenance"]["effect_library_sha256"]
        .as_str()
        .expect("the effect library is provenance");
    assert_eq!(hash.len(), 64, "a sha256, like the other two: {hash}");
    // A different deck, the same library: the hash is about the library.
    let other: serde_json::Value =
        serde_json::from_slice(&run_loam("loam-hand.criteria.toml").stdout).unwrap();
    assert_eq!(other["provenance"]["effect_library_sha256"], hash);
    assert_ne!(
        other["provenance"]["deck_sha256"],
        json["provenance"]["deck_sha256"]
    );
}

/// The `test` subcommand against the standard fixture deck, with extra flags.
fn run_flags(criteria: &str, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture("simple-ramp.txt"))
        .arg(fixture(criteria))
        .arg("--index")
        .arg(fixture("index.jsonl"))
        .args(args)
        .output()
        .expect("binary should run")
}

#[test]
fn a_question_too_wide_to_enumerate_is_answered_by_sampling() {
    // #48. A criterion correlating turn 2 with turn 6 across seven queries is a
    // hundred million compositions against a ceiling of five million, and until
    // now that was the end of the run. A block editor cannot pass a flag and
    // cannot act on advice to ask something smaller, so a refusal there is a
    // dead end rather than a lesson.
    //
    // This test is as much about the warning as about the number. An estimate
    // that reads like an exact answer is the failure this repository is named
    // against, and the fallback is only acceptable because it is impossible to
    // miss.
    let out = run_flags("too-wide.criteria.toml", &[]);
    assert!(
        out.status.success(),
        "the question gets an answer: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).expect("stdout is JSON");

    // #31: the file is several enumerations, so one question going over the
    // ceiling no longer takes the others with it.
    assert_eq!(json["method"], "mixed");
    assert_eq!(json["sampled_because"], "too_wide");
    assert_eq!(json["too_wide"]["paths"], 103_169_430u64);
    assert_eq!(json["too_wide"]["groups"], 12);
    assert_eq!(json["too_wide"]["ceiling"], 5_000_000u64);
    assert_eq!(json["trials"], 200_000);
    assert_eq!(
        json["seed"], 0,
        "a fallback is reproducible or it is a rumour"
    );

    // The estimated number says how uncertain it is, or the JSON is claiming an
    // exactness the run did not have — and the enumerated ones must not be
    // given an error bar they never had.
    for c in json["criteria"].as_array().unwrap() {
        let sampled = c["method"] == "sampled";
        assert_eq!(
            c["standard_error"].as_f64().is_some(),
            sampled,
            "{} is {} and its error bar disagrees",
            c["name"],
            c["method"]
        );
    }
    for e in json["expectations"].as_array().unwrap() {
        assert_eq!(
            e["standard_error"].as_f64().is_some(),
            e["method"] == "sampled",
            "{}",
            e["name"]
        );
    }

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("ESTIMATE"),
        "the warning has to be unmissable: {stderr}"
    );
    assert!(
        stderr.contains("too wide to enumerate exactly"),
        "it says what happened: {stderr}"
    );
    assert!(
        stderr.contains("103169430") && stderr.contains("12 groups"),
        "it says how wide the question was: {stderr}"
    );
    assert!(
        stderr.contains("5000000"),
        "and how wide it was allowed to be: {stderr}"
    );
    assert!(
        stderr.contains("200000 hands"),
        "and what it did instead: {stderr}"
    );
    assert!(
        stderr.contains("--exact"),
        "and how to get the refusal back: {stderr}"
    );
    // The warning is above the numbers rather than under them, because a reader
    // who skims stops at the first percentage.
    let banner = stderr.find("ESTIMATE").expect("the banner");
    let first_verdict = stderr.find('%').expect("a percentage");
    assert!(banner < first_verdict, "the warning comes first: {stderr}");
    // And the numbers themselves carry the error bar, so a line copied out of
    // the middle of the report cannot lose it.
    assert!(
        stderr.contains("% ± "),
        "every sampled percentage is quoted with its error: {stderr}"
    );
}

#[test]
fn exact_refuses_a_question_too_wide_rather_than_estimating_it() {
    // The other half of #48, and the reason the fallback is safe to have: the
    // cross-engine agreement tests need an oracle that either enumerates or
    // says nothing. An oracle that quietly became an estimate would be checking
    // the sampler against itself.
    let out = run_flags("too-wide.criteria.toml", &["--exact"]);
    assert!(!out.status.success(), "--exact refuses rather than answers");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("too wide to answer exactly"),
        "the refusal is unchanged: {stderr}"
    );
    assert!(
        stderr.contains("103169430 compositions across 12 groups"),
        "and still names the width: {stderr}"
    );
    assert!(
        stderr.contains("t:creature"),
        "and still names the queries that made it: {stderr}"
    );
    assert!(
        !stderr.contains("ESTIMATE"),
        "nothing was estimated: {stderr}"
    );
    assert!(
        out.stdout.is_empty(),
        "no report, because there is no answer"
    );
}

#[test]
fn a_question_that_fits_is_answered_exactly_either_way() {
    // The regression this feature is most likely to cause is a fallback that
    // fires when it should not, and the symptom would be a number that moved by
    // a tenth of a percent and a `method` nobody looked at.
    let fallback_allowed = run_flags("simple-ramp.criteria.toml", &[]);
    let exact_only = run_flags("simple-ramp.criteria.toml", &["--exact"]);
    assert!(fallback_allowed.status.success());
    assert!(exact_only.status.success());
    assert_eq!(
        fallback_allowed.stdout, exact_only.stdout,
        "--exact changes nothing about a question that fits"
    );

    let json: serde_json::Value = serde_json::from_slice(&fallback_allowed.stdout).unwrap();
    assert_eq!(json["method"], "exact");
    assert!(json.get("sampled_because").is_none());
    assert!(json.get("too_wide").is_none());
    assert!((percent(&json, "keepable opener (2-5 lands)") - 78.97).abs() < 0.01);

    let stderr = String::from_utf8_lossy(&fallback_allowed.stderr);
    assert!(
        !stderr.contains("ESTIMATE"),
        "nothing to warn about: {stderr}"
    );
    assert!(
        !stderr.contains('±'),
        "an exact answer has no error bar: {stderr}"
    );
}

#[test]
fn asking_for_both_engines_at_once_is_a_usage_error() {
    // --simulate and --exact are answers to the same question. A run that
    // honoured both would have to pick one silently, which is the one thing
    // this feature exists to avoid.
    let out = run_flags("simple-ramp.criteria.toml", &["--simulate", "--exact"]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("--simulate and --exact"),
        "it names both: {stderr}"
    );
}

#[test]
fn a_threshold_inside_the_error_bar_is_flagged_rather_than_rounded() {
    // 78.97% exactly, against a threshold of 79%. No number of hands short of
    // the whole enumeration can tell those apart, so the PASS or FAIL printed
    // here is a fact about the seed. The verdict is still computed — a
    // comparison that sometimes declines to answer is harder to build on than
    // one that is always reproducible — but it does not get to stand there
    // unqualified.
    let out = run_flags(
        "inconclusive.criteria.toml",
        &["--simulate", "--trials", "5000", "--seed", "1"],
    );
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let c = &json["criteria"][0];
    assert_eq!(c["inconclusive"], true);
    let (percent, se) = (
        c["percent"].as_f64().unwrap(),
        c["standard_error"].as_f64().unwrap() * 100.0,
    );
    assert!(
        (percent - 79.0).abs() <= 2.0 * se,
        "the fixture is only interesting while this holds: {percent} ± {se}"
    );

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("inside the error bar"),
        "the close call is called out: {stderr}"
    );
    assert!(
        stderr.contains("is this seed's answer"),
        "and says what that means: {stderr}"
    );

    // A verdict nowhere near its threshold is not worth a note, and a note on
    // every line is a note nobody reads.
    let clear = run_flags(
        "simple-ramp.criteria.toml",
        &["--simulate", "--trials", "5000", "--seed", "1"],
    );
    assert!(
        !String::from_utf8_lossy(&clear.stderr).contains("inside the error bar"),
        "no close calls here"
    );
    let clear: serde_json::Value = serde_json::from_slice(&clear.stdout).unwrap();
    for c in clear["criteria"].as_array().unwrap() {
        if c["at_least"].as_f64().is_some() {
            assert_eq!(
                c["inconclusive"], false,
                "{} is not a close call",
                c["name"]
            );
        }
    }
}

// --- The mana gate (#10) --------------------------------------------------
//
// The fixture libraries here are nine cards, which is not a deck. It is the
// only way to write a *hand* down: nine cards and a question about turn 3 means
// the whole library is in hand by then, so every deal answers the same way and
// the percentage is the hand rather than a distribution over hands.

fn run_mana(deck: &str, criteria: &str) -> std::process::Output {
    run_with(deck, criteria, "mana-index.jsonl")
}

#[test]
fn land_drops_are_use_it_or_lose_it() {
    // HANDS.md hand 4. Five Islands drawn by turn 3, three of them in play,
    // because three land drops have happened and no number of lands in hand
    // adds a fourth. The two clauses read the same query on the same turn and
    // differ by two cards, which is the hole every mana-relevant criterion in
    // this repo had before the battlefield was answerable.
    let out = run_mana("hand-4.txt", "hand-4.criteria.toml");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!((percent(&json, "five lands drawn by turn 3") - 100.0).abs() < 0.01);
    assert!((percent(&json, "three lands in play by turn 3") - 100.0).abs() < 0.01);
    assert!(
        percent(&json, "four lands in play by turn 3") == 0.0,
        "a fourth drop does not exist: {json}"
    );
    // And as an expectation, so the whole distribution is pinned rather than a
    // threshold on it: every deal puts exactly three lands in play.
    let mean = expectation(&json, "lands in play by turn 3")["mean"]
        .as_f64()
        .unwrap();
    assert!((mean - 3.0).abs() < 1e-9, "{mean}");
}

#[test]
fn the_same_two_counts_pay_on_one_hand_and_not_on_the_other() {
    // HANDS.md hands 6 and 7, which are one test. Both libraries hold a white
    // source and a blue source by turn 3, so the conjunction a user would have
    // to write without a castability primitive holds on both. One of them can
    // pay {W}{U} and the other cannot, because one Hallowed Fountain is both
    // counts and one mana.
    let six: serde_json::Value =
        serde_json::from_slice(&run_mana("hand-6.txt", "hands-6-and-7.criteria.toml").stdout)
            .unwrap();
    let seven: serde_json::Value =
        serde_json::from_slice(&run_mana("hand-7.txt", "hands-6-and-7.criteria.toml").stdout)
            .unwrap();

    for hand in [&six, &seven] {
        assert!(
            (percent(hand, "a white source and a blue source by turn 3") - 100.0).abs() < 0.01,
            "the naive counts hold on both: {hand}"
        );
    }
    assert_eq!(
        percent(&six, "{W}{U} payable on turn 3"),
        0.0,
        "one Fountain is one mana: {six}"
    );
    // Eight deals in nine. The ninth is the one where the Fountain is the card
    // left out of the opening hand: it then arrives on turn 3, has to be played
    // on turn 3, and enters tapped under the assumption below.
    assert!(
        (percent(&seven, "{W}{U} payable on turn 3") - 88.89).abs() < 0.01,
        "{seven}"
    );
    // Two pips need two lands whatever colour they are, and turn 1 has one drop.
    for hand in [&six, &seven] {
        assert_eq!(percent(hand, "{W}{U} payable on turn 1"), 0.0);
    }
    // Generic takes any land, so the turn-1 question is only about tapped-ness:
    // the Fountain pays nothing the turn it lands, and the Island pays whenever
    // it is in the opener, which is seven deals in nine.
    assert_eq!(percent(&six, "{1} payable on turn 1"), 0.0);
    assert!((percent(&seven, "{1} payable on turn 1") - 77.78).abs() < 0.01);
}

#[test]
fn a_land_that_chooses_whether_to_enter_tapped_says_which_way_it_was_read() {
    // HANDS.md hand 8. `otag:tapland` does not hold the shocklands —
    // `otag:conditional-tapland` does, and membership of it settles nothing on
    // its own, because "you may pay 2 life" is the pilot's decision. The run
    // makes it pessimistically and does not get to make it quietly: the
    // assumption moves numbers and nobody wrote it down.
    let out = run_mana("hand-7.txt", "hands-6-and-7.criteria.toml");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("Hallowed Fountain"),
        "names the card it assumed about: {stderr}"
    );
    assert!(
        stderr.contains("enter tapped"),
        "says which way it assumed: {stderr}"
    );
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        json["assumed_tapped"],
        serde_json::json!(["Hallowed Fountain"])
    );

    // And not on a run that asked no mana question, whatever the deck holds: a
    // note that fires on every run is a note nobody reads.
    let quiet = run_mana("hand-7.txt", "drawn-only.criteria.toml");
    let quiet_err = String::from_utf8_lossy(&quiet.stderr);
    assert!(
        !quiet_err.contains("enter tapped"),
        "nothing was assumed here: {quiet_err}"
    );
    let quiet_json: serde_json::Value = serde_json::from_slice(&quiet.stdout).unwrap();
    assert!(quiet_json.get("assumed_tapped").is_none(), "{quiet_json}");
}

#[test]
fn an_index_that_cannot_say_what_a_land_makes_refuses_the_question() {
    // The same failure as an unfetched oracle tag, one field along: an index
    // with no `produces` reports every land as making nothing and answers a
    // confident 0.00%, and one with no tapland tag reports every land as
    // untapped and answers a number the deck cannot reach. Both are refused.
    let out = run_with(
        "simple-ramp.txt",
        "cast-three-mana.criteria.toml",
        "index.jsonl",
    );
    assert!(!out.status.success(), "should refuse");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("gauntlet sync"),
        "says how to fix it: {stderr}"
    );
    assert!(
        stderr.contains("three mana by turn 3"),
        "names the question that asked: {stderr}"
    );
}

#[test]
fn a_mana_question_beside_a_live_effect_is_refused_with_the_remedy_named() {
    // Two answers to one land drop, and still refused rather than arbitrated —
    // but the refusal names what to write rather than telling you to ask the
    // two halves in separate files. Picking one silently is the failure; asking
    // is the remedy.
    let out = run_loam("mana-with-routing.criteria.toml");
    assert!(!out.status.success(), "should refuse");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("which land you played"), "{stderr}");
    assert!(
        stderr.contains("[land_drop]") && stderr.contains("prefer"),
        "names the remedy: {stderr}"
    );
    assert!(
        stderr.contains("two mana by turn 2"),
        "names the question: {stderr}"
    );
}

fn run_lands(deck: &str) -> serde_json::Value {
    let out = run_with(deck, "lands-read.criteria.toml", "lands-index.jsonl");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

/// What the run says it read one land as, from the JSON.
fn read_as<'a>(json: &'a serde_json::Value, card: &str) -> &'a str {
    json["assumed_mana"]
        .as_array()
        .unwrap_or_else(|| panic!("no assumed_mana: {json}"))
        .iter()
        .find(|a| a["card"] == card)
        .unwrap_or_else(|| panic!("{card} is not named: {json}"))["reading"]
        .as_str()
        .unwrap()
}

#[test]
fn a_fetchland_pays_the_colour_of_the_land_it_can_find() {
    // HANDS.md hand 38. Two Misty Rainforests, four Islands, one Forest and
    // five Bolts: a Misty finds an untapped Forest or Island, so it is a green
    // source and a blue one. Green on turn 1 is then any of three cards in the
    // opening seven, 1 - C(9,7)/C(12,7) = 95.45%, where the Forest alone was
    // 1 - C(11,7)/C(12,7) = 58.33%.
    let json = run_lands("hand-fetchland.txt");
    assert!(
        (percent(&json, "{G} payable on turn 1") - 95.45).abs() < 0.01,
        "{json}"
    );
    // Six blue sources in twelve cards: every seven holds one.
    assert!((percent(&json, "{U} payable on turn 1") - 100.0).abs() < 0.01);
    // And generic did not move: a fetchland always paid that.
    assert!((percent(&json, "{1} payable on turn 1") - 100.0).abs() < 0.01);
    // Named, with what it was read as and the assumption under it.
    let reading = read_as(&json, "Misty Rainforest");
    assert!(reading.contains("{U}{G}"), "{reading}");
    assert!(reading.contains("untapped"), "{reading}");
}

#[test]
fn a_land_with_no_mana_ability_pays_nothing() {
    // HANDS.md hand 39. Maze of Ith, one Island and eight Bolts: two land
    // drops and one mana, whatever order they come in.
    let json = run_lands("hand-maze.txt");
    assert_eq!(percent(&json, "{2} payable on turn 3"), 0.0, "{json}");
    // Turn 1 pays {1} when the Island is in the opening seven, 7/10 — not
    // when either land is, which was 1 - C(8,7)/C(10,7) = 93.33%.
    assert!(
        (percent(&json, "{1} payable on turn 1") - 70.0).abs() < 0.01,
        "{json}"
    );
    assert!(read_as(&json, "Maze of Ith").contains("no mana"));
}

#[test]
fn a_colour_with_a_condition_on_it_is_not_counted() {
    // HANDS.md hand 39, the other half. Castle Doom, Spire of Industry and Exotic Orchard are
    // listed by Scryfall as making every colour. None makes blue without a
    // condition this engine cannot see, so the Island is the only blue source
    // and {U}{U} is never there — but all four lands pay generic.
    let json = run_lands("hand-doom.txt");
    assert_eq!(percent(&json, "{U}{U} payable on turn 4"), 0.0, "{json}");
    assert!((percent(&json, "{4} payable on turn 4") - 100.0).abs() < 0.01);
    assert!(read_as(&json, "Castle Doom").contains("{C}"));
    assert!(read_as(&json, "Spire of Industry").contains("{C}"));
    assert!(read_as(&json, "Exotic Orchard").contains("generic"));
    assert!(
        json["assumed_mana"]
            .as_array()
            .unwrap()
            .iter()
            .all(|a| a["card"] != "Island"),
        "an Island is read at face value: {json}"
    );
}

#[test]
fn every_land_read_other_than_at_face_value_is_named_on_stderr_too() {
    let out = run_with(
        "hand-named.txt",
        "lands-read.criteria.toml",
        "lands-index.jsonl",
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    for card in ["Urza's Saga", "Izzet Boilerworks", "Evolving Wilds"] {
        assert!(stderr.contains(card), "{card} is not named: {stderr}");
    }
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(read_as(&json, "Urza's Saga").contains("three turns"));
    assert!(read_as(&json, "Izzet Boilerworks").contains("one mana"));
    let wilds = read_as(&json, "Evolving Wilds");
    assert!(
        wilds.contains("tapped") && wilds.contains("{U}{G}"),
        "{wilds}"
    );

    // And not on a run that asked no mana question.
    let quiet = run_with(
        "hand-named.txt",
        "drawn-only.criteria.toml",
        "lands-index.jsonl",
    );
    let quiet_json: serde_json::Value = serde_json::from_slice(&quiet.stdout).unwrap();
    assert!(quiet_json.get("assumed_mana").is_none(), "{quiet_json}");
}

fn run_hand_twelve(criteria: &str) -> std::process::Output {
    run_with("hand-12.txt", criteria, "lantern-index.jsonl")
}

#[test]
fn a_declared_priority_lets_one_file_hold_the_filtering_and_the_mana() {
    // HANDS.md hand 12, which is the thing the refusal above was costing. Two
    // files, one deck, one question each way: the only difference between them
    // is which land they play first, and on turn 1 that is a factor of two.
    //
    // Worked on paper. Twelve cards, seven in the opener, so a named card is
    // out of the opening hand with probability 5/12. Lantern castable on turn 1
    // needs an untapped land in play, which is the Island; under "surveil
    // first" that happens only when the Sewers was left out, so it is the
    // openers holding the Island and the Lantern and not the Sewers,
    // C(9,5)/C(12,7) = 126/792. Under "untapped first" the Sewers is irrelevant
    // and it is C(10,5)/C(12,7) = 252/792, exactly twice as many.
    let surveil_first = run_hand_twelve("hand-12-surveil-first.criteria.toml");
    let untapped_first = run_hand_twelve("hand-12-untapped-first.criteria.toml");
    assert!(surveil_first.status.success(), "should answer, not refuse");
    assert!(untapped_first.status.success(), "should answer, not refuse");
    let surveil: serde_json::Value = serde_json::from_slice(&surveil_first.stdout).unwrap();
    let untapped: serde_json::Value = serde_json::from_slice(&untapped_first.stdout).unwrap();

    let turn_one = "Lantern castable on turn 1";
    assert!((percent(&surveil, turn_one) - 100.0 * 126.0 / 792.0).abs() < 0.01);
    assert!((percent(&untapped, turn_one) - 100.0 * 252.0 / 792.0).abs() < 0.01);

    // And the routing half is live in both, on the same file, which is what
    // could not be written at all before: the surveil fires either way, one
    // turn apart, and by turn 2 it has looked either way.
    let binned = "a Bolt binned by turn 2";
    assert!((percent(&surveil, binned) - percent(&untapped, binned)).abs() < 0.01);
    assert!(percent(&surveil, binned) > 0.0);

    // The turn-2 answer reverses, which is the Lantern tradeoff rather than a
    // rounding artefact: playing the tapland first costs turn 1 and pays for
    // itself by turn 2, because the surveil dug a card deeper before the draw.
    let turn_two = "Lantern castable on turn 2";
    assert!(
        percent(&surveil, turn_two) > percent(&untapped, turn_two),
        "filtering first should be ahead by turn 2: {} vs {}",
        percent(&surveil, turn_two),
        percent(&untapped, turn_two)
    );
}

#[test]
fn a_run_that_resolved_a_land_drop_by_policy_says_which_policy() {
    // The non-negotiable half of #54. A number that depended on a declared
    // priority and did not name it is indistinguishable from one the tool
    // decided for you, which is the failure this whole project is written
    // against — so the list is on stderr and in the JSON, beside the
    // tapped-ness assumptions it is the sibling of.
    let out = run_hand_twelve("hand-12-surveil-first.criteria.toml");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("land drop"), "{stderr}");
    assert!(stderr.contains("otag:surveil"), "names the list: {stderr}");
    assert!(
        stderr.contains("then any other land"),
        "names the tier nobody wrote: {stderr}"
    );
    assert!(stderr.contains("Ties:"), "states the tie rule: {stderr}");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        json["land_drop"]["prefer"],
        serde_json::json!(["otag:surveil"])
    );
    assert!(json["land_drop"]["tie_break"].is_string(), "{json}");

    // And a run that declared none does not grow the field: "nobody arbitrated
    // this" is a different fact from "the list was empty".
    let quiet: serde_json::Value =
        serde_json::from_slice(&run_loam("loam-yard.criteria.toml").stdout).unwrap();
    assert!(quiet.get("land_drop").is_none(), "{quiet}");
}

#[test]
fn both_engines_answer_a_declared_land_drop_the_same_way() {
    // The sampler walks the same `Board`, so it learned the policy by learning
    // nothing: a disagreement here is a disagreement about how a path is
    // produced rather than about which land was played.
    let exact: serde_json::Value =
        serde_json::from_slice(&run_hand_twelve("hand-12-surveil-first.criteria.toml").stdout)
            .unwrap();
    let sampled_out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture("hand-12.txt"))
        .arg(fixture("hand-12-surveil-first.criteria.toml"))
        .arg("--index")
        .arg(fixture("lantern-index.jsonl"))
        .arg("--simulate")
        .output()
        .expect("binary should run");
    let sampled: serde_json::Value = serde_json::from_slice(&sampled_out.stdout).unwrap();
    for name in [
        "Lantern castable on turn 1",
        "Lantern castable on turn 2",
        "a Bolt binned by turn 2",
    ] {
        let (a, b) = (percent(&exact, name), percent(&sampled, name));
        assert!((a - b).abs() < 0.5, "{name}: exact {a} vs sampled {b}");
    }
}

#[test]
fn a_preference_that_names_no_land_here_says_so_and_still_answers() {
    // The same treatment a criteria query matching nothing gets: a fact about
    // the deck rather than an error in the file. The tier below it does the
    // work, and the run does not pretend the list decided anything it did not.
    let out = run_hand_twelve("hand-12-idle-preference.criteria.toml");
    assert!(out.status.success(), "should answer");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("matches no land in this deck"), "{stderr}");
}

#[test]
fn lands_drawn_and_lands_played_agree_when_the_turn_allows_both() {
    // Worked rather than assumed, because it is the reason none of the numbers
    // in this file moved. Every land clause in the fixtures asks for N lands by
    // turn T with N <= T, and by turn T there have been T drops — so "two lands
    // drawn" and "two lands played" are the same set of hands. The two clauses
    // below are the same query on the same turn in different zones, and they
    // come back equal to the last digit.
    let out = run("commander-on-two.criteria.toml");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let drawn = percent(&json, "two lands drawn by turn 2");
    let played = percent(&json, "two lands in play by turn 2");
    assert_eq!(drawn, played, "{json}");
    assert!((drawn - 86.10).abs() < 0.01, "{drawn}");
}

#[test]
fn both_engines_answer_a_mana_question_the_same_way() {
    // The sampler walks the same `Board`, so a disagreement here is a
    // disagreement about how a path is produced rather than about what the
    // lands did. 200,000 hands of a nine-card library put the standard error
    // at 0.07 points.
    let exact: serde_json::Value =
        serde_json::from_slice(&run_mana("hand-7.txt", "hands-6-and-7.criteria.toml").stdout)
            .unwrap();
    let sampled_out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture("hand-7.txt"))
        .arg(fixture("hands-6-and-7.criteria.toml"))
        .arg("--index")
        .arg(fixture("mana-index.jsonl"))
        .arg("--simulate")
        .output()
        .expect("binary should run");
    let sampled: serde_json::Value = serde_json::from_slice(&sampled_out.stdout).unwrap();
    for name in [
        "{W}{U} payable on turn 3",
        "{W}{U} payable on turn 1",
        "{1} payable on turn 1",
    ] {
        let (a, b) = (percent(&exact, name), percent(&sampled, name));
        assert!((a - b).abs() < 0.5, "{name}: exact {a} vs sampled {b}");
    }
}

#[test]
fn an_easy_question_does_not_pay_for_a_hard_one_beside_it() {
    // #31, end to end and in the form the issue put it: refusing an easy
    // question because it shares a file with a hard one is not honest, and
    // neither is estimating it. The same two questions are asked twice — once
    // beside a criterion nothing can enumerate, once alone — and the numbers
    // have to be the same numbers, not close ones.
    let beside = run_flags("too-wide.criteria.toml", &[]);
    let alone = run_flags("too-wide-alone.criteria.toml", &[]);
    assert!(beside.status.success() && alone.status.success());
    let beside: serde_json::Value = serde_json::from_slice(&beside.stdout).unwrap();
    let alone: serde_json::Value = serde_json::from_slice(&alone.stdout).unwrap();

    assert_eq!(beside["method"], "mixed");
    assert_eq!(alone["method"], "exact", "nothing here is wide at all");

    let find = |json: &serde_json::Value, kind: &str, name: &str| -> serde_json::Value {
        json[kind]
            .as_array()
            .expect("an array")
            .iter()
            .find(|q| q["name"] == name)
            .unwrap_or_else(|| panic!("no {kind} named {name}"))
            .clone()
    };

    let shared = find(&beside, "criteria", "a land by turn 6");
    let solo = find(&alone, "criteria", "a land by turn 6");
    assert_eq!(shared["method"], "exact", "it was never the wide one");
    assert_eq!(shared["probability"], solo["probability"]);
    assert!(
        shared["standard_error"].is_null(),
        "an enumerated answer has no error to report"
    );

    let shared = find(&beside, "expectations", "lands by turn 6");
    let solo = find(&alone, "expectations", "lands by turn 6");
    assert_eq!(shared["method"], "exact");
    assert_eq!(shared["mean"], solo["mean"]);
    assert_eq!(shared["distribution"], solo["distribution"]);
}

#[test]
fn a_criterion_correlating_two_turns_is_not_narrowed_away() {
    // The narrowing collapses the draws between two turns nobody reads. A
    // criterion that reads both is the case where that would answer a
    // different question, so it keeps them — and the way to see that it did is
    // that the conjunction comes out strictly below either half, which a
    // collapsed enumeration could not produce.
    let exact = run_flags("cross-turn.criteria.toml", &[]);
    assert!(exact.status.success());
    let exact: serde_json::Value = serde_json::from_slice(&exact.stdout).unwrap();
    assert_eq!(exact["method"], "exact");

    let both = percent(&exact, "two lands on turn 1, three by turn 3");
    let late = percent(&exact, "three lands by turn 3");
    let early = percent(&exact, "two lands on turn 1");
    assert!(both < late, "{both} vs {late}");
    assert!(both < early, "{both} vs {early}");

    // And the independent check: the sampler walks real hands turn by turn and
    // has no notion of a narrowing at all, so it is the oracle for whether the
    // enumerated number is the right one.
    let sampled = run_flags(
        "cross-turn.criteria.toml",
        &["--simulate", "--trials", "200000", "--seed", "7"],
    );
    let sampled: serde_json::Value = serde_json::from_slice(&sampled.stdout).unwrap();
    for c in sampled["criteria"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let got = c["percent"].as_f64().unwrap();
        let se = c["standard_error"].as_f64().unwrap() * 100.0;
        let want = percent(&exact, name);
        assert!(
            (got - want).abs() < 4.0 * se,
            "{name}: sampled {got} vs enumerated {want}, {:.2} SE away",
            (got - want).abs() / se
        );
    }
}

/// A run's own account of how it enumerated, as the JSON carries it.
fn enumerations(json: &serde_json::Value) -> &Vec<serde_json::Value> {
    json["enumerations"]
        .as_array()
        .expect("every run reports how it enumerated")
}

#[test]
fn a_cost_is_enumerated_on_the_colours_it_demands() {
    // #55 end to end. Twelve cards in five mana profiles, asked whether
    // `{1}{U}` could have been paid: three of those profiles make no blue, so
    // they are one source to this question however differently they read on
    // the card. The run says which colours it kept and how wide that left it.
    let out = run_with(
        "manabase.txt",
        "blue-on-three.criteria.toml",
        "mana-index.jsonl",
    );
    assert!(out.status.success());
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["method"], "exact");

    let walked = enumerations(&json);
    assert_eq!(walked.len(), 1, "one question, one enumeration");
    assert_eq!(walked[0]["pips"], serde_json::json!(["{U}"]));
    assert_eq!(walked[0]["groups"], 5);
    assert_eq!(walked[0]["method"], "exact");
    assert_eq!(
        walked[0]["criteria"],
        serde_json::json!(["{1}{U} on turn 3"])
    );

    // The independent check, and the only one that is not this engine
    // agreeing with itself: the sampler deals real hands over the un-narrowed
    // manabase and knows nothing about any of this.
    let sampled = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture("manabase.txt"))
        .arg(fixture("blue-on-three.criteria.toml"))
        .arg("--index")
        .arg(fixture("mana-index.jsonl"))
        .args(["--simulate", "--trials", "400000", "--seed", "3"])
        .output()
        .expect("binary should run");
    let sampled: serde_json::Value = serde_json::from_slice(&sampled.stdout).unwrap();
    let name = "{1}{U} on turn 3";
    let (exact, estimate) = (percent(&json, name), percent(&sampled, name));
    let se = sampled["criteria"][0]["standard_error"].as_f64().unwrap() * 100.0;
    assert!(
        (exact - estimate).abs() < 4.0 * se,
        "narrowed {exact} vs sampled {estimate}, {:.2} SE away",
        (exact - estimate).abs() / se
    );
}

#[test]
fn a_declared_priority_is_enumerated_on_the_whole_palette() {
    // The negative control at the boundary that decides it. The same cost
    // over the same manabase, with the land drop declared: the priority plays
    // the first land it is holding and ranks two lands this cost cannot tell
    // apart, so merging them would change which one was played. The run keeps
    // all six pips and pays for them.
    let out = run_with(
        "manabase.txt",
        "blue-on-three-ranked.criteria.toml",
        "mana-index.jsonl",
    );
    assert!(out.status.success());
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let walked = enumerations(&json);
    assert_eq!(
        walked[0]["pips"],
        serde_json::json!(["{W}", "{U}", "{B}", "{R}", "{G}", "{C}"]),
        "a priority reads the manabase for a reason no cost can state"
    );
    let ranked = walked[0]["groups"].as_u64().unwrap();

    let narrowed = run_with(
        "manabase.txt",
        "blue-on-three.criteria.toml",
        "mana-index.jsonl",
    );
    let narrowed: serde_json::Value = serde_json::from_slice(&narrowed.stdout).unwrap();
    assert!(
        ranked > enumerations(&narrowed)[0]["groups"].as_u64().unwrap(),
        "and it costs groups, which is the price of being right"
    );

    // Still the right answer for the question it is now asking, which is a
    // different question: the drops are the ones the file declared.
    let sampled = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture("manabase.txt"))
        .arg(fixture("blue-on-three-ranked.criteria.toml"))
        .arg("--index")
        .arg(fixture("mana-index.jsonl"))
        .args(["--simulate", "--trials", "400000", "--seed", "3"])
        .output()
        .expect("binary should run");
    let sampled: serde_json::Value = serde_json::from_slice(&sampled.stdout).unwrap();
    let name = "{1}{U} on turn 3";
    let (exact, estimate) = (percent(&json, name), percent(&sampled, name));
    let se = sampled["criteria"][0]["standard_error"].as_f64().unwrap() * 100.0;
    assert!(
        (exact - estimate).abs() < 4.0 * se,
        "declared {exact} vs sampled {estimate}, {:.2} SE away",
        (exact - estimate).abs() / se
    );
}

#[test]
fn a_run_says_how_it_enumerated_question_by_question() {
    // The other half of #55, and the same argument as the provenance block:
    // since #31 a file is several enumerations and only the widest *refused*
    // one reached the output, so the group and composition counts this project
    // quotes about its own narrowings could not be reproduced from a run that
    // performed them.
    let out = run("simple-ramp.criteria.toml");
    assert!(out.status.success());
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let walked = enumerations(&json);
    assert!(walked.len() > 1, "this file is several questions");

    // Every question in the file is answered by exactly one of them.
    let mut answered: Vec<&str> = Vec::new();
    for class in walked {
        assert!(class["groups"].as_u64().unwrap() >= 1);
        assert!(class["compositions"].as_f64().unwrap() >= 1.0);
        assert_eq!(class["method"], "exact");
        assert!(
            class["pips"].is_null(),
            "nothing here asks whether a cost could be paid"
        );
        for kind in ["criteria", "expectations"] {
            for name in class[kind].as_array().unwrap() {
                answered.push(name.as_str().unwrap());
            }
        }
    }
    let mut asked: Vec<&str> = json["criteria"]
        .as_array()
        .unwrap()
        .iter()
        .chain(json["expectations"].as_array().unwrap())
        .map(|q| q["name"].as_str().unwrap())
        .collect();
    asked.sort_unstable();
    answered.sort_unstable();
    assert_eq!(asked, answered, "every question, enumerated exactly once");

    // And the narrowing it reports is the one it performed: a class keeps the
    // queries it reads and no others.
    let opener = walked
        .iter()
        .find(|c| c["criteria"] == serde_json::json!(["keepable opener (2-5 lands)"]))
        .expect("the opener criterion has an enumeration of its own");
    assert_eq!(opener["queries"], serde_json::json!(["t:land"]));
    assert_eq!(opener["turns"], serde_json::json!([0]));
    assert_eq!(opener["reading"], "cumulative");
    assert_eq!(opener["groups"], 2, "lands and everything else");
}

#[test]
fn a_sampled_question_still_says_what_it_would_have_cost() {
    // A class that went over the ceiling is the one a caller most needs the
    // width of, and the one a run used to describe only in prose. It reports
    // the width it would have walked and `"sampled"` beside it, so the reason
    // it is an estimate is a number rather than an adjective.
    let out = run_flags("too-wide.criteria.toml", &[]);
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["method"], "mixed");
    let walked = enumerations(&json);
    let refused: Vec<&serde_json::Value> =
        walked.iter().filter(|c| c["method"] == "sampled").collect();
    assert_eq!(refused.len(), 1, "one class went over, not the file");
    assert!(
        refused[0]["compositions"].as_f64().unwrap()
            > json["too_wide"]["ceiling"].as_f64().unwrap()
    );
    // The widest refused class is what the top-level `too_wide` describes, so
    // the two have to agree rather than be two measurements of one run.
    assert_eq!(refused[0]["compositions"], json["too_wide"]["paths"]);
    assert_eq!(refused[0]["groups"], json["too_wide"]["groups"]);
}

// --- The declared budget (#10) --------------------------------------------

fn run_budget(deck: &str) -> std::process::Output {
    run_with(deck, "six-opts.criteria.toml", "budget-index.jsonl")
}

#[test]
fn one_island_and_six_opts_casts_one_opt_end_to_end() {
    // HANDS.md hands 1, 2 and 3, which are one test rather than three: the same
    // file against three seven-card hands that differ by a single card, and the
    // claim is that the count of castings moves while the count of cards in
    // hand does not.
    //
    // Hand 1 plays the Island, taps it and casts one Opt. Hand 2 swaps the
    // Island for Undercity Sewers, which enters tapped, and casts none. Hand 3
    // holds seven Opts and no land, and does nothing at all. All three hold six
    // or more Opts in the opening hand, which is the number a model that fired
    // on the holding would have reported as castings.
    let hands = [
        ("hand-1.txt", 100.0, 1.0),
        ("hand-2.txt", 0.0, 0.0),
        ("hand-3.txt", 0.0, 0.0),
    ];
    for (deck, first, mean) in hands {
        let out = run_budget(deck);
        assert!(
            out.status.success(),
            "{deck} should answer: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert!(
            (percent(&json, "an Opt cast on turn 1") - first).abs() < 0.01,
            "{deck}: an Opt on turn 1 is {}",
            percent(&json, "an Opt cast on turn 1")
        );
        assert_eq!(
            percent(&json, "two Opts cast on turn 1"),
            0.0,
            "{deck}: one land is never two Opts"
        );
        assert_eq!(
            percent(&json, "six Opts in the opening hand"),
            100.0,
            "{deck}: the cards are all there, which is what holding them is not"
        );
        assert!(
            (expectation(&json, "Opts cast by turn 1")["mean"]
                .as_f64()
                .unwrap()
                - mean)
                .abs()
                < 1e-9,
            "{deck}: mean castings"
        );
    }
}

#[test]
fn the_budget_agrees_with_the_sampler() {
    // The oracle. A budget is a new thing for the walk to do on every path, so
    // it is a new way for the two engines to disagree — and they share the
    // board, so a disagreement here would be about how a path is produced
    // rather than about what happens along it.
    for deck in ["hand-1.txt", "hand-2.txt", "hand-3.txt"] {
        let exact: serde_json::Value = serde_json::from_slice(&run_budget(deck).stdout).unwrap();
        let sampled = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
            .arg("test")
            .arg(fixture(deck))
            .arg(fixture("six-opts.criteria.toml"))
            .arg("--index")
            .arg(fixture("budget-index.jsonl"))
            .arg("--simulate")
            .arg("--trials")
            .arg("20000")
            .output()
            .expect("binary should run");
        let sampled: serde_json::Value = serde_json::from_slice(&sampled.stdout).unwrap();
        for name in [
            "an Opt cast on turn 1",
            "two Opts cast on turn 1",
            "six Opts in the opening hand",
        ] {
            assert!(
                (percent(&exact, name) - percent(&sampled, name)).abs() < 1.0,
                "{deck}, {name}: {} exact against {} sampled",
                percent(&exact, name),
                percent(&sampled, name)
            );
        }
    }
}

fn run_yard(deck: &str, extra: &[&str]) -> serde_json::Value {
    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture(deck))
        .arg(fixture("loam-cast.criteria.toml"))
        .arg("--index")
        .arg(fixture("yard-index.jsonl"))
        .args(extra)
        .output()
        .expect("binary should run");
    assert!(
        out.status.success(),
        "{deck} should answer: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.contains("nothing routes a card to the graveyard"),
        "{deck}: the line names a sorcery, so the graveyard is a destination: {stderr}"
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn a_sorcery_the_line_casts_resolves_into_the_graveyard() {
    // HANDS.md hands 34 and 35, which are one test rather than two: the same
    // file against two nine-card hands of tapped lands, one making green and
    // one not. On the play every card is in hand by turn 3, so every deal is
    // the same deal and each answer is a yes or a no, worked out on paper:
    //
    // Hand 34 plays a tapped Jungle Hollow on turns 1 and 2, so turn 2 has one
    // untapped land and Loam costs two. Turn 3 has two, casts Loam, and the
    // sorcery resolves into the graveyard: there by turn 3, not by turn 2, and
    // no longer in hand. Hand 35's Tranquil Coves make no green, so Loam is
    // never cast, never in the yard, and still in hand -- which is what makes
    // the graveyard count one that moves with the casting rather than one that
    // reads the holding.
    let hands = [
        // (deck, yard by 3, yard by 2, cast by 3, in hand on 3)
        ("hand-34.txt", 100.0, 0.0, 100.0, 0.0),
        ("hand-35.txt", 0.0, 0.0, 0.0, 100.0),
    ];
    for (deck, yard3, yard2, cast3, hand3) in hands {
        let json = run_yard(deck, &[]);
        for (name, want) in [
            ("Loam in the graveyard by turn 3", yard3),
            ("Loam in the graveyard by turn 2", yard2),
            ("Loam cast by turn 3", cast3),
            ("Loam in hand on turn 3", hand3),
        ] {
            assert!(
                (percent(&json, name) - want).abs() < 1e-9,
                "{deck}, {name}: {} against {want}",
                percent(&json, name)
            );
        }
        // A card is in one zone at a time: the cast Loam left the library by
        // being drawn and the hand by being cast, and is not counted twice.
        assert_eq!(
            expectation(&json, "Loam in the library on turn 3")["mean"],
            0.0,
            "{deck}: nine cards, all drawn by turn 3"
        );
        let yard = json["zones"]
            .as_array()
            .unwrap()
            .iter()
            .find(|z| z["zone"] == "graveyard")
            .expect("the graveyard is asked about");
        assert_eq!(
            yard["reachable"], true,
            "{deck}: a line naming a sorcery reaches the yard, cast or not"
        );
    }
}

#[test]
fn a_sorcery_in_the_graveyard_agrees_with_the_sampler() {
    // The oracle, on the same pair. The engines share the board, so a
    // disagreement here would be about how a path is produced rather than
    // where a resolved spell went.
    for deck in ["hand-34.txt", "hand-35.txt"] {
        let exact = run_yard(deck, &[]);
        let sampled = run_yard(deck, &["--simulate", "--trials", "20000"]);
        for name in [
            "Loam in the graveyard by turn 3",
            "Loam in the graveyard by turn 2",
            "Loam in hand on turn 3",
        ] {
            assert!(
                (percent(&exact, name) - percent(&sampled, name)).abs() < 1.0,
                "{deck}, {name}: {} exact against {} sampled",
                percent(&exact, name),
                percent(&sampled, name)
            );
        }
    }
}

#[test]
fn a_run_that_reaches_the_graveyard_names_the_dredgers_it_never_dredged() {
    // ADR-0017: dredge is a may and the engine never takes it, so a run whose
    // line can put Life from the Loam (Dredge 3) in the graveyard says so, by
    // name, in the report and the JSON.
    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture("hand-34.txt"))
        .arg(fixture("loam-cast.criteria.toml"))
        .arg("--index")
        .arg(fixture("yard-index.jsonl"))
        .output()
        .expect("binary should run");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("note: this run never dredges. Life from the Loam has dredge"),
        "the floor is named: {stderr}"
    );
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        json["never_dredged"],
        serde_json::json!(["Life from the Loam"])
    );

    // And a run where nothing reaches the graveyard declined no dredge: the
    // same card, held rather than cast, is not named.
    let held = run_loam("loam-hand.criteria.toml");
    let stderr = String::from_utf8_lossy(&held.stderr);
    assert!(!stderr.contains("never dredges"), "{stderr}");
    let json: serde_json::Value = serde_json::from_slice(&held.stdout).unwrap();
    assert!(json.get("never_dredged").is_none(), "{json}");
}

fn run_held(deck: &str, extra: &[&str]) -> serde_json::Value {
    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture(deck))
        .arg(fixture("lantern-held.criteria.toml"))
        .arg("--index")
        .arg(fixture("tutor-index.jsonl"))
        .args(extra)
        .output()
        .expect("binary should run");
    assert!(
        out.stdout.starts_with(b"{"),
        "{deck} should answer: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn a_permanent_the_line_casts_is_on_the_battlefield_only_once_it_is_cast() {
    // HANDS.md hand 43, two columns of one table. Nine cards on the play, so
    // turn 1 has seen seven and the Lantern is among them on 7/9 of deals.
    //
    // Eight Islands: every opener holds six, turn 1 plays one and casts the
    // Lantern for {1} wherever it is in the seven. Cast, on the battlefield,
    // and not in hand, 7/9 each; by turn 3 every card has been seen, so it is
    // in play on every deal.
    //
    // Eight Lightning Bolts: no land, so no mana and no cast. The Lantern is
    // in hand on 7/9 of deals and on the battlefield on none of them. No
    // `[land_drop]` is declared, which is the case #94 was about: a card the
    // line casts is not a land the run could have played.
    let seven_ninths = 77.78;
    let hands = [
        // (deck, cast by 1, battlefield on 1, hand on 1, battlefield by 3)
        ("hand-43.txt", seven_ninths, seven_ninths, 0.0, 100.0),
        ("hand-43-no-lands.txt", 0.0, 0.0, seven_ninths, 0.0),
    ];
    for (deck, cast1, field1, hand1, field3) in hands {
        let json = run_held(deck, &[]);
        for (name, want) in [
            ("Lantern cast by turn 1", cast1),
            ("Lantern on the battlefield on turn 1", field1),
            ("Lantern in hand on turn 1", hand1),
            ("Lantern on the battlefield by turn 3", field3),
        ] {
            assert_eq!(percent(&json, name), want, "{deck}, {name}");
        }
    }
}

#[test]
fn a_permanent_held_in_hand_agrees_with_the_sampler() {
    for deck in ["hand-43.txt", "hand-43-no-lands.txt"] {
        let exact = run_held(deck, &[]);
        let sampled = run_held(deck, &["--simulate", "--trials", "20000"]);
        for name in [
            "Lantern cast by turn 1",
            "Lantern on the battlefield on turn 1",
            "Lantern in hand on turn 1",
            "Lantern on the battlefield by turn 3",
        ] {
            assert!(
                (percent(&exact, name) - percent(&sampled, name)).abs() < 1.0,
                "{deck}, {name}: {} exact against {} sampled",
                percent(&exact, name),
                percent(&sampled, name)
            );
        }
    }
}

fn run_commander(deck: &str) -> std::process::Output {
    run_with(deck, "commander.criteria.toml", "commander-index.jsonl")
}

#[test]
fn the_commander_is_cast_from_the_command_zone_on_the_turn_four_lands_pay_for_it() {
    // HANDS.md hand 37, three columns of one table. Rashmi and Ragavan costs
    // {1}{G}{U}{R} and starts in the command zone: never drawn, always there,
    // and the line spends the turn's lands on it like any other spell.
    //
    // Twelve lands of the right colours cast it on turn 4 and not turn 3,
    // because turn 3 has three lands. Three lands and nine spells never cast
    // it. Twelve Forests have four lands on turn 4 every time, and still never
    // cast it — the count is not the colours. It is never in hand, it is cast
    // once and no more, and a gate beside the line asks what the line left.
    // `None` is a number this column does not claim.
    type Row = (&'static str, [Option<f64>; 3]);
    let rows: [Row; 8] = [
        (
            "commander cast by turn 3",
            [Some(0.0), Some(0.0), Some(0.0)],
        ),
        (
            "commander cast by turn 4",
            [Some(100.0), Some(0.0), Some(0.0)],
        ),
        (
            "commander cast twice by turn 5",
            [Some(0.0), Some(0.0), Some(0.0)],
        ),
        (
            "commander on the battlefield by turn 4",
            [Some(100.0), Some(0.0), Some(0.0)],
        ),
        (
            "commander in hand by turn 5",
            [Some(0.0), Some(0.0), Some(0.0)],
        ),
        ("a red mana left on turn 4", [Some(0.0), None, Some(0.0)]),
        ("a red mana left on turn 5", [Some(100.0), None, Some(0.0)]),
        (
            "four lands in play by turn 4",
            [Some(100.0), Some(0.0), Some(100.0)],
        ),
    ];
    let decks = [
        "hand-commander.txt",
        "hand-commander-three.txt",
        "hand-commander-mono.txt",
    ];
    for (column, deck) in decks.into_iter().enumerate() {
        let out = run_commander(deck);
        assert!(
            out.status.success(),
            "{deck} should answer: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        for (name, expected) in &rows {
            let Some(expected) = expected[column] else {
                continue;
            };
            let got = percent(&json, name);
            assert!(
                (got - expected).abs() < 1e-9,
                "{deck}, {name}: {got} where the hand says {expected}"
            );
        }
    }
}

#[test]
fn the_commander_agrees_with_the_sampler() {
    // The two engines share the board, so a disagreement here is about how a
    // path is produced — and a commander is a card no path ever deals.
    for deck in ["hand-commander.txt", "hand-commander-three.txt"] {
        let exact: serde_json::Value = serde_json::from_slice(&run_commander(deck).stdout).unwrap();
        let sampled = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
            .arg("test")
            .arg(fixture(deck))
            .arg(fixture("commander.criteria.toml"))
            .arg("--index")
            .arg(fixture("commander-index.jsonl"))
            .arg("--simulate")
            .arg("--trials")
            .arg("20000")
            .output()
            .expect("binary should run");
        let sampled: serde_json::Value = serde_json::from_slice(&sampled.stdout).unwrap();
        for c in exact["criteria"].as_array().unwrap() {
            let name = c["name"].as_str().unwrap();
            assert!(
                (percent(&exact, name) - percent(&sampled, name)).abs() < 1.5,
                "{deck}, {name}: {} exact against {} sampled",
                percent(&exact, name),
                percent(&sampled, name)
            );
        }
    }
}

#[test]
fn a_run_that_cast_by_policy_says_which_policy() {
    // The non-negotiable half, and the same one #54 has: a number that turned
    // on a declared priority and did not name it is indistinguishable from one
    // the tool decided for you. The budget's version carries one extra claim,
    // because its list is not a preference over the whole deck — a spell it
    // does not name is not cast, and no reader could work that out from the
    // percentage.
    let out = run_budget("hand-1.txt");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("spells cast here are decided"), "{stderr}");
    assert!(
        stderr.contains("name:\\\"Opt\\\""),
        "names the list: {stderr}"
    );
    assert!(
        stderr.contains("is not cast at all"),
        "states what silence means: {stderr}"
    );
    assert!(stderr.contains("Ties:"), "states the tie rule: {stderr}");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        json["casting"]["prefer"],
        serde_json::json!(["name:\"Opt\""])
    );
    assert!(json["casting"]["tie_break"].is_string(), "{json}");

    // And a run that declared none has no field at all, which is the other
    // fact: it cast nothing, rather than casting by some default.
    let plain: serde_json::Value =
        serde_json::from_slice(&run("simple-ramp.criteria.toml").stdout).unwrap();
    assert!(plain.get("casting").is_none(), "{plain}");
}

#[test]
fn counting_castings_with_no_priority_is_refused_with_the_remedy_named() {
    // The budget's version of the land drop's refusal, over the other
    // resource. Which spell you cast out of one turn's mana is a decision, and
    // a tool that picked would report a line nobody chose.
    let out = run_with(
        "hand-1.txt",
        "cast-no-priority.criteria.toml",
        "budget-index.jsonl",
    );
    assert!(!out.status.success(), "should refuse");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("[casting]"), "names the remedy: {stderr}");
    assert!(stderr.contains("prefer"), "{stderr}");
    assert!(
        stderr.contains("one Opt cast"),
        "names the question that asked: {stderr}"
    );
}

#[test]
fn the_enumerations_block_names_the_colours_the_deck_made_it_read() {
    // The width a budget costs, said out loud. The criteria file names no
    // colour at all — it asks how many Opts were cast — and the enumeration
    // still tells a blue source from every other land, because the *card data*
    // says Opt costs {U}. That is a grouping decision nothing in the file
    // states, which is exactly the kind this block exists to report.
    let json: serde_json::Value = serde_json::from_slice(&run_budget("hand-1.txt").stdout).unwrap();
    let enumerations = json["enumerations"].as_array().unwrap();
    assert!(!enumerations.is_empty());
    for class in enumerations {
        assert_eq!(class["pips"], serde_json::json!(["{U}"]), "{class}");
        assert_eq!(class["reading"], "per-turn", "a budget reads the turns");
        assert_eq!(class["method"], "exact");
    }
}

// --- tutors -----------------------------------------------------------------

fn run_tutor(deck: &str, criteria: &str) -> std::process::Output {
    run_with(deck, criteria, "tutor-index.jsonl")
}

#[test]
fn a_tutor_fetches_the_card_it_names_and_the_run_says_what_it_fetched() {
    // #18's cheap half, and **the pair is the test rather than either half of
    // it**. One deck, two criteria files differing only by an `[[effect]]`
    // block, three numbers: one that must not move, one that must, and one
    // that must move the other way.
    //
    // Twelve cards, four Islands, one Trinket Mage at `{2}{U}` and one Lantern
    // of Insight at `{1}`. Turn 4 on the play has seen ten of the twelve, so a
    // named card is still in the library on exactly 2/12 of deals — which is
    // the third row, and it is the row the fetch empties.
    let off: serde_json::Value =
        serde_json::from_slice(&run_tutor("hand-tutor.txt", "tutor-off.criteria.toml").stdout)
            .unwrap();
    let out = run_tutor("hand-tutor.txt", "tutor-on.criteria.toml");
    let on: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();

    // The tutor is cast just as often either way. It has to be: what it does
    // when it resolves cannot change whether the pool paid for it.
    let cast = "Trinket Mage cast by turn 4";
    assert_eq!(percent(&off, cast), 74.24);
    assert_eq!(
        percent(&on, cast),
        74.24,
        "casting it cannot depend on this"
    );
    // And the line it exists for does move, by more than a rounding error.
    let both = "Trinket Mage and a Lantern both cast by turn 4";
    assert_eq!(percent(&off, both), 59.09, "drawing both halves");
    assert_eq!(percent(&on, both), 71.82, "fetching the second one");
    // The other half of a fetch, and the half that needed the population to
    // stop being fixed: the card is gone from the library. 2/12 is 16.67%.
    let left = "Lantern of Insight still in the library on turn 4";
    assert_eq!(percent(&off, left), 16.67);
    assert_eq!(
        percent(&on, left),
        1.52,
        "all but the deals that cast nothing"
    );

    // And the run names the policy it used, because a number that hinged on a
    // declared priority and did not name it is the bug this project exists to
    // prevent.
    let effect = &on["effects"][0];
    assert_eq!(effect["fetch"][0], "name:\"Lantern of Insight\"");
    assert_eq!(effect["to"], "hand");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("fetches, to your hand"),
        "should say so on stderr too: {stderr}"
    );
    assert!(
        stderr.contains("Lantern of Insight"),
        "and name what it went and got: {stderr}"
    );
    // A file that declares no tutor has no `effects` entry at all, which is the
    // other fact: that run fetched nothing.
    assert_eq!(off["effects"].as_array().expect("array").len(), 0);
}

fn run_seeker(deck: &str, criteria: &str, extra: &[&str]) -> serde_json::Value {
    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture(deck))
        .arg(fixture(criteria))
        .arg("--index")
        .arg(fixture("yard-index.jsonl"))
        .args(extra)
        .output()
        .expect("binary should run");
    assert!(
        out.status.success(),
        "{deck} {criteria} should answer: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn spellseeker_fetches_the_loam_and_the_loam_it_fetched_is_cast_into_the_graveyard() {
    // HANDS.md hand 36. Twelve cards on the play: ten untapped lands, one
    // Spellseeker at {2}{U}, one Life from the Loam at {1}{G}. A seven-card
    // opener holds at least five lands, so turn N always has N sources, and
    // the line casts Loam first, then Spellseeker. Every figure is a count of
    // the 132 orderings of where the two spells sit in the twelve, worked on
    // paper (positions from 0; turn 4 has seen positions 0 to 9):
    //
    // * Spellseeker cast by turn 3: it is in the first nine, unless the Loam
    //   arrives on turn 3 (position 8), when the Loam takes two of the three
    //   mana. 9/12 - (1/12)(8/11) = 91/132 = 68.94%. Declaring what it does
    //   when it resolves cannot move this, and no blue makes it zero.
    // * Loam in the graveyard by turn 4, drawn: it arrives by turn 4 and two
    //   lands are there by then, so 10/12 = 83.33%. Fetched: add the deals
    //   where it is in the last two and Spellseeker resolved by turn 3, so the
    //   fetched Loam is cast on turn 4 -- (2/12)(9/11) = 18/132. 128/132 =
    //   96.97%. A Spellseeker first cast on turn 4 fetches too late: one mana
    //   is left and Loam costs two.
    // * Loam still in the library on turn 4: drawn, 2/12 = 16.67%. Fetched,
    //   only where Spellseeker is in the last two with it: 2/132 = 1.52%.
    // * Loam in the graveyard by turn 5, which is the row that says the line
    //   is read again after the fetch. Drawn, 11/12 = 91.67%. Fetched, every
    //   deal: the one Loam turn 5 has not seen is found by a Spellseeker cast
    //   by turn 4, or by one first cast on turn 5, when five lands pay {2}{U}
    //   and then {1}{G} for the Loam it just put in hand. A line read once,
    //   top to bottom, has passed the Loam by then: 131/132 = 99.24%.
    let cases = [
        // (deck, criteria, seeker by 3, yard by 4, library on 4, yard by 5)
        (
            "hand-36.txt",
            "seeker-off.criteria.toml",
            68.94,
            83.33,
            16.67,
            91.67,
        ),
        (
            "hand-36.txt",
            "seeker-on.criteria.toml",
            68.94,
            96.97,
            1.52,
            100.0,
        ),
        (
            "hand-36-no-blue.txt",
            "seeker-on.criteria.toml",
            0.0,
            83.33,
            16.67,
            91.67,
        ),
    ];
    for (deck, criteria, seeker, yard, library, yard5) in cases {
        let json = run_seeker(deck, criteria, &[]);
        for (name, want) in [
            ("Spellseeker cast by turn 3", seeker),
            ("Loam in the graveyard by turn 4", yard),
            ("Loam still in the library on turn 4", library),
            ("Loam in the graveyard by turn 5", yard5),
        ] {
            assert_eq!(percent(&json, name), want, "{deck} {criteria}, {name}");
        }
    }
}

#[test]
fn spellseeker_fetching_the_loam_agrees_with_the_sampler() {
    for (deck, criteria) in [
        ("hand-36.txt", "seeker-on.criteria.toml"),
        ("hand-36-no-blue.txt", "seeker-on.criteria.toml"),
    ] {
        let exact = run_seeker(deck, criteria, &[]);
        let sampled = run_seeker(deck, criteria, &["--simulate", "--trials", "20000"]);
        for name in [
            "Spellseeker cast by turn 3",
            "Loam in the graveyard by turn 4",
            "Loam still in the library on turn 4",
            "Loam in the graveyard by turn 5",
        ] {
            assert!(
                (percent(&exact, name) - percent(&sampled, name)).abs() < 1.0,
                "{deck}, {name}: {} exact against {} sampled",
                percent(&exact, name),
                percent(&sampled, name)
            );
        }
    }
}

#[test]
fn a_fetchland_leaves_the_battlefield_and_thins_the_library() {
    // The same pair over the other trigger, and it is the claim the deck-
    // thinning argument turns on. Twelve cards: two Misty Rainforests, five
    // basics, five Bolts.
    //
    // Three rows again. The fetchland is **drawn** just as often either way —
    // it is a card, and declaring what it does cannot change when it turns up.
    // It is **on the battlefield** far less often, because it sacrificed
    // itself. And the basics left in the library fall, which is the thinning.
    let off: serde_json::Value =
        serde_json::from_slice(&run_tutor("hand-fetchland.txt", "fetch-off.criteria.toml").stdout)
            .unwrap();
    let on: serde_json::Value =
        serde_json::from_slice(&run_tutor("hand-fetchland.txt", "fetch-on.criteria.toml").stdout)
            .unwrap();

    let drawn = "a fetchland drawn by turn 3";
    assert_eq!(percent(&off, drawn), 95.45);
    assert_eq!(
        percent(&on, drawn),
        95.45,
        "a card is drawn when it is drawn"
    );
    // Not zero: with two fetchlands and five basics in twelve cards, the
    // basics sometimes run out, and a tutor that finds nothing fetches
    // nothing — so the fetchland stays where it is.
    let played = "a fetchland on the battlefield by turn 3";
    assert_eq!(percent(&off, played), 95.45);
    assert_eq!(
        percent(&on, played),
        18.48,
        "cracked unless there is nothing left"
    );
    // And a land drop is still a land drop: whatever is standing there on turn
    // 1, something is.
    let land = "a land in play on turn 1";
    assert_eq!(percent(&off, land), 100.0);
    assert_eq!(percent(&on, land), 100.0);

    let basics = "basics left in the library on turn 3";
    let mean = |j: &serde_json::Value| expectation(j, basics)["mean"].as_f64().unwrap();
    assert!((mean(&off) - 1.25).abs() < 1e-9, "was {}", mean(&off));
    assert!(
        mean(&on) < mean(&off) - 0.5,
        "the thinning, which is the whole argument: {} against {}",
        mean(&on),
        mean(&off)
    );
}

#[test]
fn a_tutor_that_nothing_would_fire_is_refused_by_name() {
    // Both triggers, and the same argument each way: a fetch happens at a
    // point in the game the run has to be able to name. A land-drop fetch
    // replaces the land that made the drop, so a run with no declared priority
    // cannot say what it fetched; a cast fetch fires when the declared line
    // casts the card, so with no line there is nothing to fire it.
    let drop = run_tutor("hand-fetchland.txt", "fetch-no-land-drop.criteria.toml");
    assert!(!drop.status.success(), "should refuse");
    let stderr = String::from_utf8_lossy(&drop.stderr);
    assert!(
        stderr.contains("[land_drop]") && stderr.contains("otag:fetchland"),
        "names the remedy and the effect: {stderr}"
    );

    let cast = run_tutor("hand-tutor.txt", "fetch-no-casting.criteria.toml");
    assert!(!cast.status.success(), "should refuse");
    let stderr = String::from_utf8_lossy(&cast.stderr);
    assert!(
        stderr.contains("[casting]") && stderr.contains("Trinket Mage"),
        "names the remedy and the effect: {stderr}"
    );
}

#[test]
fn a_fetched_land_is_counted_and_not_tapped_for() {
    // The line between the half of a fetchland this engine answers exactly and
    // the half it will not answer at all. What left the library is a
    // subtraction; what the land it found taps for on the turn it arrives is a
    // fact about the *spell* that fetched it — Scalding Tarn untapped,
    // Terramorphic Expanse tapped — and `otag:fetchland` holds both.
    let out = run_tutor("hand-fetchland.txt", "fetch-mana.criteria.toml");
    assert!(!out.status.success(), "should refuse");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("Terramorphic Expanse"),
        "names the card that makes it a real distinction: {stderr}"
    );
    // And the other refusal at the same seam: a battlefield fetch may only
    // name lands, because a spell has to be cast to get there.
    let spell = run_tutor("hand-fetchland.txt", "fetch-non-land.criteria.toml");
    assert!(!spell.status.success(), "should refuse");
    let stderr = String::from_utf8_lossy(&spell.stderr);
    assert!(
        stderr.contains("Lightning Bolt"),
        "names the card it cannot put there: {stderr}"
    );
}

fn run_hand_forty(criteria: &str, extra: &[&str]) -> serde_json::Value {
    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture("hand-40.txt"))
        .arg(fixture(criteria))
        .arg("--index")
        .arg(fixture("tutor-index.jsonl"))
        .args(extra)
        .output()
        .expect("binary should run");
    assert!(
        out.stdout.starts_with(b"{"),
        "{criteria} should answer: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn tezzeret_the_seeker_puts_the_lantern_onto_the_battlefield_the_turn_he_resolves() {
    // HANDS.md hand 40, both columns. Twelve cards on the play: turn 5 has
    // seen eleven and made five drops. The Lantern is on the battlefield by
    // turn 5 unless it is the twelfth card, and on that deal the Seeker was
    // among the eleven, is cast on turn 5 and -1 puts it down. The Seeker's
    // own casting cannot move, and neither can the Lantern's: a fetched
    // Lantern was never cast. 37/44: the Seeker in the first eleven, less the
    // deals where the Lantern is eleventh and takes one of turn 5's five mana.
    let columns = [
        // (file, Seeker cast, Lantern in play, Lantern cast, Lantern in library)
        ("hand-40-off.criteria.toml", 84.09, 91.67, 91.67, 8.33),
        ("hand-40-on.criteria.toml", 84.09, 100.0, 91.67, 0.0),
    ];
    for (file, seeker, field, cast, library) in columns {
        let json = run_hand_forty(file, &[]);
        for (name, want) in [
            ("Tezzeret the Seeker cast by turn 5", seeker),
            ("Lantern on the battlefield by turn 5", field),
            ("Lantern cast by turn 5", cast),
            ("Lantern still in the library on turn 5", library),
        ] {
            assert_eq!(percent(&json, name), want, "{file}, {name}");
        }
    }
}

#[test]
fn what_the_seeker_puts_down_is_on_the_battlefield_the_turn_he_is_cast() {
    // HANDS.md hand 44, at the file boundary now that it opens. The line does
    // not name the Lantern, so it reaches the battlefield only off the Seeker:
    // on turn 5, on the 1/12 of deals where it is the twelfth card, and on no
    // earlier turn. On the other 11/12 it was drawn and is held.
    let json = run_hand_forty("hand-44.criteria.toml", &[]);
    for (name, want) in [
        ("Tezzeret the Seeker cast by turn 5", 91.67),
        ("Lantern on the battlefield on turn 4", 0.0),
        ("Lantern on the battlefield on turn 5", 8.33),
        ("Lantern still in the library on turn 5", 0.0),
        ("Lantern in hand on turn 5", 91.67),
    ] {
        assert_eq!(percent(&json, name), want, "{name}");
    }
}

#[test]
fn the_seekers_battlefield_fetch_agrees_with_the_sampler() {
    for file in [
        "hand-40-on.criteria.toml",
        "hand-40-off.criteria.toml",
        "hand-44.criteria.toml",
    ] {
        let exact = run_hand_forty(file, &[]);
        let sampled = run_hand_forty(file, &["--simulate", "--trials", "20000"]);
        for criterion in exact["criteria"].as_array().unwrap() {
            let name = criterion["name"].as_str().unwrap();
            assert!(
                (percent(&exact, name) - percent(&sampled, name)).abs() < 1.0,
                "{file}, {name}: {} exact against {} sampled",
                percent(&exact, name),
                percent(&sampled, name)
            );
        }
    }
}

fn run_tutor_json(deck: &str, criteria: &str, extra: &[&str]) -> (serde_json::Value, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture(deck))
        .arg(fixture(criteria))
        .arg("--index")
        .arg(fixture("tutor-index.jsonl"))
        .args(extra)
        .output()
        .expect("binary should run");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.stdout.starts_with(b"{"),
        "{criteria} should answer: {stderr}"
    );
    (serde_json::from_slice(&out.stdout).unwrap(), stderr)
}

#[test]
fn dizzy_spells_transmute_is_billed_at_what_the_transmute_costs() {
    // HANDS.md hand 41, both columns. Twelve cards on the play. Declared,
    // nothing can transmute before turn 3, so the Lantern is cast by turn 2
    // exactly when it is among the first eight cards, 8/12. Billed at the
    // printed {U}, a Dizzy Spell among the first eight tutors it on turn 1 or
    // 2 and the line casts it by turn 2 too: 1 - C(4,2)/C(12,2) = 60/66. By
    // turn 4 both have found it unless both are the last two, 1/66.
    let columns = [
        // (file, Dizzy Spell played by 2, Lantern cast by 2, Lantern cast by 4)
        ("hand-41-printed.criteria.toml", 66.67, 90.91, 98.48),
        ("hand-41-declared.criteria.toml", 0.0, 66.67, 98.48),
    ];
    for (file, dizzy, by_two, by_four) in columns {
        let (json, _) = run_tutor_json("hand-41.txt", file, &[]);
        for (name, want) in [
            ("Dizzy Spell played by turn 2", dizzy),
            ("Lantern cast by turn 2", by_two),
            ("Lantern cast by turn 4", by_four),
        ] {
            assert_eq!(percent(&json, name), want, "{file}, {name}");
        }
    }
}

#[test]
fn buried_alive_puts_up_to_three_cids_into_the_graveyard() {
    // Issue #137, on buried-alive.txt: twelve cards on the play, and Buried
    // Alive cast on turn 3 whenever it is among the first nine, 9/12. The
    // library is then the three cards left, a random three of the eleven
    // others, and the search takes every Cid among them.
    // * A Cid in the graveyard: 9/12 × (1 - C(8,3)/C(11,3)) = 9/12 × 109/165,
    //   49.55%.
    // * All three: 9/12 × 1/165, 0.45%.
    // * The mean there: 9/12 × 3 × 3/11 = 0.6136, and out of the library's
    //   3 × 3/12 = 0.75 drawn alone, which leaves 0.1364.
    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture("buried-alive.txt"))
        .arg(fixture("buried-alive.criteria.toml"))
        .arg("--index")
        .arg(fixture("buried-alive-index.jsonl"))
        .output()
        .expect("binary should run");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    let json: serde_json::Value =
        serde_json::from_slice(&out.stdout).unwrap_or_else(|_| panic!("should answer: {stderr}"));
    assert_eq!(percent(&json, "a Cid in the graveyard by turn 3"), 49.55);
    assert_eq!(
        percent(&json, "all three Cids in the graveyard by turn 3"),
        0.45
    );
    assert_eq!(
        expectation(&json, "Cids in the graveyard on turn 3")["mean"],
        0.6136
    );
    assert_eq!(
        expectation(&json, "Cids in the library on turn 3")["mean"],
        0.1364
    );
    // And the run says where it put them and how many a search takes.
    let effect = &json["effects"][0];
    assert_eq!(effect["to"], "graveyard", "{json}");
    assert_eq!(effect["up_to"], 3, "{json}");
    assert!(
        stderr.contains("and fetches up to 3, to your graveyard, each the first of these"),
        "{stderr}"
    );
}

#[test]
fn traumatize_mills_half_the_library_it_finds() {
    // Issue #138, on traumatize.txt: sixteen cards on the play, and
    // Traumatize cast on turn 5 whenever it is among the first eleven, 11/16.
    // The library is then five cards, a random five of the fifteen others,
    // and it mills two of them.
    // * A Cid in the graveyard: 11/16 × (1 - C(12,2)/C(15,2)) = 11/16 ×
    //   39/105, 25.54%.
    // * The mean there: 11/16 × 2 × 3/15 = 0.275.
    // * In the library: 5/16 × 3 × 4/15 uncast, and 11/16 × 3 × 3/15 after
    //   the two, 0.6625.
    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture("traumatize.txt"))
        .arg(fixture("traumatize.criteria.toml"))
        .arg("--index")
        .arg(fixture("traumatize-index.jsonl"))
        .output()
        .expect("binary should run");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    let json: serde_json::Value =
        serde_json::from_slice(&out.stdout).unwrap_or_else(|_| panic!("should answer: {stderr}"));
    assert_eq!(percent(&json, "a Cid in the graveyard by turn 5"), 25.54);
    assert_eq!(
        expectation(&json, "Cids in the graveyard on turn 5")["mean"],
        0.275
    );
    assert_eq!(
        expectation(&json, "Cids in the library on turn 5")["mean"],
        0.6625
    );
    assert_eq!(json["method"], "exact", "{json}");
    // And the run says it milled half, in the words the file used.
    assert_eq!(json["effects"][0]["mill"], "half", "{json}");
    assert!(
        stderr.contains("(mill half the library, on cast)"),
        "{stderr}"
    );
}

/// The JSON and the stderr of `gauntlet test` on a fixture deck and criteria
/// file, against the upkeep fixtures' index.
fn upkeep_run(name: &str, extra: &[&str]) -> (serde_json::Value, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture(&format!("{name}.txt")))
        .arg(fixture(&format!("{name}.criteria.toml")))
        .arg("--index")
        .arg(fixture("upkeep-index.jsonl"))
        .args(extra)
        .output()
        .expect("binary should run");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    let json: serde_json::Value =
        serde_json::from_slice(&out.stdout).unwrap_or_else(|_| panic!("should answer: {stderr}"));
    (json, stderr)
}

#[test]
fn stillness_in_motion_mills_three_each_upkeep_after_it_is_cast() {
    // Issue #139, on stillness.txt: twenty cards on the play, and the
    // standard library's Stillness in Motion. Cast on turn 2 when it is among
    // the first eight, 8/20, it mills three on turn 3 and three on turn 4:
    // six of the other nineteen cards. Cast on turn 3 when it is the ninth,
    // 1/20, it mills three on turn 4. Which six or three does not depend on
    // the mill coming before the draw, the library being shuffled; HANDS.md
    // hand 63 is where the order shows.
    // * A Cid in the graveyard: 8/20 × (1 - C(16,6)/C(19,6)) + 1/20 × (1 -
    //   C(16,3)/C(19,3)), 30.30%.
    // * The mean there: 8/20 × 6 × 3/19 + 1/20 × 3 × 3/19 = 0.4026.
    let (json, stderr) = upkeep_run("stillness", &[]);
    assert_eq!(percent(&json, "a Cid in the graveyard by turn 4"), 30.30);
    let (sampled, _) = upkeep_run("stillness", &["--simulate", "--trials", "40000"]);
    let s = percent(&sampled, "a Cid in the graveyard by turn 4");
    assert!((s - 30.30).abs() < 1.0, "the sampler agrees: {s}");
    assert_eq!(
        expectation(&json, "Cids in the graveyard on turn 4")["mean"],
        0.4026
    );
    assert_eq!(json["method"], "exact", "{json}");
    let effect = &json["effects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["on"] == "upkeep")
        .unwrap_or_else(|| panic!("{json}"));
    assert_eq!(effect["mill"], 3, "{json}");
    assert!(effect.get("grows").is_none(), "{json}");
    // The run says when it fired, and what it assumed of the table.
    assert!(stderr.contains("(mill 3, on upkeep)"), "{stderr}");
    assert!(stderr.contains("before that turn's draw"), "{stderr}");
    assert!(
        stderr.contains("ASSUMED: it stays on the battlefield"),
        "{stderr}"
    );
    assert!(effect["assumes"]
        .as_str()
        .is_some_and(|a| a.contains("no opponent removes it")));
}

#[test]
fn out_of_the_tombs_mills_two_more_at_each_upkeep() {
    // Issue #139, on tombs.txt: thirty-one cards on the play. Cast on turn 3
    // when it is among the first nine, 9/31, it mills two on turn 4 and four
    // on turn 5: six of the other thirty. Cast on turn 4 when it is the tenth,
    // 1/31, it mills two on turn 5.
    // * A Cid in the graveyard: 9/31 × (1 - C(27,6)/C(30,6)) + 1/31 × (1 -
    //   C(27,2)/C(30,2)), 15.18%.
    // * The mean there: 9/31 × 6 × 3/30 + 1/31 × 2 × 3/30 = 0.1806.
    let (json, stderr) = upkeep_run("tombs", &[]);
    assert_eq!(percent(&json, "a Cid in the graveyard by turn 5"), 15.18);
    let (sampled, _) = upkeep_run("tombs", &["--simulate", "--trials", "40000"]);
    let s = percent(&sampled, "a Cid in the graveyard by turn 5");
    assert!((s - 15.18).abs() < 1.0, "the sampler agrees: {s}");
    assert_eq!(
        expectation(&json, "Cids in the graveyard on turn 5")["mean"],
        0.1806
    );
    assert_eq!(json["method"], "exact", "{json}");
    let effect = &json["effects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["on"] == "upkeep")
        .unwrap_or_else(|| panic!("{json}"));
    assert_eq!((&effect["mill"], &effect["grows"]), (&2.into(), &2.into()));
    assert!(
        stderr.contains("2 more each time: 2, 4, 6, ..."),
        "{stderr}"
    );
}

#[test]
fn a_run_prints_the_declared_cost_beside_the_printed_one() {
    // The bill is a declaration, so the run says what it billed, what the
    // card prints, whose effect said so, and that a `cast` clause counts the
    // play as a casting of the card.
    let (json, stderr) = run_tutor_json("hand-41.txt", "hand-41-declared.criteria.toml", &[]);
    let declared = &json["casting"]["declared_costs"][0];
    assert_eq!(declared["card"], "Dizzy Spell", "{json}");
    assert_eq!(declared["billed"], "{1}{U}{U}", "{json}");
    assert_eq!(declared["printed"], "{U}", "{json}");
    assert_eq!(declared["effect"], "name:\"Dizzy Spell\"", "{json}");
    assert!(
        stderr.contains("Dizzy Spell: billed {1}{U}{U}, printed {U}")
            && stderr.contains("counts it as a casting"),
        "{stderr}"
    );
    // And a line whose effects declare none says nothing about it.
    let (json, _) = run_tutor_json("hand-41.txt", "hand-41-printed.criteria.toml", &[]);
    assert!(json["casting"].get("declared_costs").is_none(), "{json}");
}

#[test]
fn whir_of_invention_at_x_one_is_billed_the_pilots_x() {
    // HANDS.md hand 50. Twelve cards on the play, a drop every turn. At X = 1
    // Whir costs four, so it is never cast on turn 3, which is where an {X}
    // read as zero would cast it. By turn 4 ten cards are seen: it is cast
    // when it is among them, 10/12, less the deals where the Lantern is the
    // tenth card and takes one of turn 4's four mana first, (1/12)(9/11):
    // 101/132. The Lantern is cast when it is among the ten, 10/12; it is on
    // the battlefield then, or when Whir is cast with it still in the
    // library, (2/12)(10/11): 130/132. It is still in the library only when
    // both are the last two, 2/132.
    let (json, stderr) = run_tutor_json("hand-50.txt", "hand-50.criteria.toml", &[]);
    for (name, want) in [
        ("Whir of Invention cast by turn 3", 0.0),
        ("Whir of Invention cast by turn 4", 76.52),
        ("Lantern on the battlefield by turn 4", 98.48),
        ("Lantern cast by turn 4", 83.33),
        ("Lantern still in the library on turn 4", 1.52),
    ] {
        assert_eq!(percent(&json, name), want, "{name}");
    }
    // Improvise is named, as ADR-0018 names every cost reducer: Whir pays
    // its declared four whole, so this is a floor.
    assert!(
        stderr.contains("Whir of Invention: billed {1}{U}{U}{U}, printed {X}{U}{U}{U}")
            && stderr.contains("Cost reductions are not modelled")
            && json["casting"]["printed_cost"][0] == "Whir of Invention",
        "{stderr}"
    );
}

#[test]
fn an_x_spell_the_line_names_is_refused_unless_its_effect_declares_the_cost() {
    // The {X} refusal lifts only for a card whose effect says what the pilot
    // pays; without one it stands, and names that as the remedy.
    let out = run_tutor("hand-50.txt", "whir-no-cost.criteria.toml");
    assert!(!out.status.success(), "should refuse");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("Whir of Invention") && stderr.contains("{X}") && stderr.contains("cost ="),
        "{stderr}"
    );
}

#[test]
fn a_declared_cost_decides_which_colours_the_class_tells_apart() {
    // The pips a class is narrowed on come from the line's costs. Whir's
    // printed cost is never read, so the only blue the run is asked about is
    // the declared {1}{U}{U}{U}: were it left out, an Island and a Forest
    // would be one kind of land making no colour, and Whir never cast. With
    // it, three Islands and seven Forests: Whir is cast by turn 4 when the
    // two cards turn 4 has not seen are neither an Island nor Whir, C(8,2) of
    // C(12,2) pairs, less the deals where both are Forests and the Lantern is
    // the tenth card and takes a mana first, (21/66)(1/10): 259/660.
    let (json, _) = run_tutor_json("hand-50-two-colours.txt", "hand-50.criteria.toml", &[]);
    assert_eq!(percent(&json, "Whir of Invention cast by turn 4"), 39.24);
    assert_eq!(percent(&json, "Whir of Invention cast by turn 3"), 0.0);
}

#[test]
fn a_declared_cost_agrees_with_the_sampler() {
    for (deck, file) in [
        ("hand-41.txt", "hand-41-declared.criteria.toml"),
        ("hand-41.txt", "hand-41-printed.criteria.toml"),
        ("hand-50.txt", "hand-50.criteria.toml"),
    ] {
        let (exact, _) = run_tutor_json(deck, file, &[]);
        let (sampled, _) = run_tutor_json(deck, file, &["--simulate", "--trials", "20000"]);
        for criterion in exact["criteria"].as_array().unwrap() {
            let name = criterion["name"].as_str().unwrap();
            assert!(
                (percent(&exact, name) - percent(&sampled, name)).abs() < 1.0,
                "{file}, {name}: {} exact against {} sampled",
                percent(&exact, name),
                percent(&sampled, name)
            );
        }
    }
}

#[test]
fn a_cast_that_could_put_a_land_onto_the_battlefield_needs_the_drop_declared() {
    // Rampant Growth (ADR-0025): a land a cast puts down is counted beside the
    // lands played, which only a declared drop names, so with none it is
    // refused. Refused on what the query can match in this deck, so the
    // Seeker's own entry is refused the moment it could find an Island.
    let out = run_tutor("hand-40.txt", "seeker-finds-land.criteria.toml");
    assert!(!out.status.success(), "should refuse");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("matches 10 lands") && stderr.contains("[land_drop]"),
        "{stderr}"
    );
    // And the other thing a cast cannot put there: an instant or a sorcery is
    // not a permanent, and would otherwise be counted in play.
    let out = run_tutor("hand-40-bolt.txt", "seeker-finds-bolt.criteria.toml");
    assert!(!out.status.success(), "should refuse");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("Lightning Bolt") && stderr.contains("not a permanent"),
        "{stderr}"
    );
}

#[test]
fn expedition_map_goes_and_gets_urzas_saga_and_the_saga_gets_the_lantern() {
    // HANDS.md hand 42, both columns: sixteen cards on the play, the line
    // naming only the Map. The Map's casting cannot move. The activation, paid
    // before turn 3's drop out of two Islands where the Saga is what that drop
    // would rather play, makes the fetched Saga turn 3's land and chapter III
    // turn 5's: the Saga played by turn 3 goes 9/16 -> 26249/34320, and the
    // Lantern on the battlefield by turn 5 goes hand 17's 1/4 -> 3977/12870
    // (docs/research/tutor-routes-hands.py). A sacrificed Map is gone: turn
    // 5 holds one only on the deals whose pool never paid its {2}.
    let columns = [
        // (file, Map on turn 1, Saga by 3, Lantern by 5, Map in play on 5)
        ("hand-42-off.criteria.toml", 43.02, 56.25, 25.0, 69.19),
        ("hand-42-on.criteria.toml", 43.02, 76.48, 30.9, 1.24),
    ];
    for (file, map, saga, lantern, standing) in columns {
        let (json, _) = run_tutor_json("hand-42.txt", file, &[]);
        for (name, want) in [
            ("Expedition Map cast on turn 1", map),
            ("Urza's Saga played by turn 3", saga),
            ("Lantern on the battlefield by turn 5", lantern),
            ("Expedition Map on the battlefield on turn 5", standing),
        ] {
            assert_eq!(percent(&json, name), want, "{file}, {name}");
        }
    }
}

#[test]
fn a_run_says_what_an_activation_costs_and_when_it_is_paid() {
    let (json, stderr) = run_tutor_json("hand-42.txt", "hand-42-on.criteria.toml", &[]);
    let map = &json["effects"][0];
    assert_eq!(map["on"], "activate", "{json}");
    assert_eq!(map["cost"], "{2}", "{json}");
    assert_eq!(map["sacrifice"], true, "{json}");
    assert!(
        stderr.contains("pays {2} to activate a copy it put into play, sacrificing it")
            && stderr.contains("before it only where what it fetches is a land [land_drop] ranks"),
        "{stderr}"
    );
    // The Map is cast for what is printed on it: {2} is not its cast.
    assert!(json["casting"].get("declared_costs").is_none(), "{json}");
}

#[test]
fn an_activation_the_sampler_plays_agrees_with_the_enumeration() {
    for file in ["hand-42-on.criteria.toml", "hand-42-off.criteria.toml"] {
        let (exact, _) = run_tutor_json("hand-42.txt", file, &[]);
        let (sampled, _) =
            run_tutor_json("hand-42.txt", file, &["--simulate", "--trials", "20000"]);
        for criterion in exact["criteria"].as_array().unwrap() {
            let name = criterion["name"].as_str().unwrap();
            assert!(
                (percent(&exact, name) - percent(&sampled, name)).abs() < 1.0,
                "{file}, {name}: {} exact against {} sampled",
                percent(&exact, name),
                percent(&sampled, name)
            );
        }
    }
}

#[test]
fn artificers_intuition_discards_an_artifact_chosen_by_the_list_and_finds_the_lantern() {
    // HANDS.md hand 61, all three columns: thirteen cards on the play, ten of
    // them Islands, so turn t always has t lands. The casting row cannot move:
    // Intuition is cast by turn 2 when it is among the first eight cards,
    // unless the Lantern, listed first, is the eighth and takes a mana on
    // turn 2 — 8/13 - (7/13)(1/12) = 89/156. The Lantern is on the
    // battlefield by turn 4 when it is among the first ten cards, 10/13, and
    // the activation adds the deals where it is not and Intuition and the
    // Shredder both are: (3/13)(10·9)/(12·11) = 45/286, for 265/286. The
    // Shredder is discarded exactly when both are seen by turn 4, 15/26. With
    // a list that names no artifact card nothing pays the cost.
    let columns = [
        // (file, Intuition by 2, Lantern by 4, Shredder in the graveyard by 4)
        ("hand-61-off.criteria.toml", 57.05, 76.92, 0.0),
        ("hand-61-on.criteria.toml", 57.05, 92.66, 57.69),
        ("hand-61-unlisted.criteria.toml", 57.05, 76.92, 0.0),
    ];
    for (file, intuition, lantern, shredder) in columns {
        let (json, _) = run_tutor_json("hand-61.txt", file, &[]);
        for (name, want) in [
            ("Artificer's Intuition cast by turn 2", intuition),
            ("Lantern on the battlefield by turn 4", lantern),
            ("Codex Shredder in the graveyard by turn 4", shredder),
        ] {
            assert_eq!(percent(&json, name), want, "{file}, {name}");
        }
    }
}

#[test]
fn a_run_says_a_discard_in_an_activations_cost_is_paid_only_with_what_the_list_names() {
    let (json, stderr) = run_tutor_json("hand-61.txt", "hand-61-on.criteria.toml", &[]);
    let intuition = &json["effects"][0];
    assert_eq!(intuition["on"], "activate", "{json}");
    assert_eq!(intuition["cost"], "{U}", "{json}");
    assert_eq!(intuition["discard"], 1, "{json}");
    assert!(
        stderr.contains("pays {U} to activate a copy it put into play")
            && stderr.contains(
                "and discards 1 matching \"t:artifact\" as part of that cost: only a card the \
                 [discard] list names pays it, and without one it is not activated"
            )
            && stderr.contains("nor does a discard an activation's cost makes"),
        "{stderr}"
    );
}

#[test]
fn a_discard_in_an_activations_cost_with_no_list_is_refused_and_names_the_remedy() {
    // Which artifact card pays for Intuition is the pilot's. With no list
    // the activation could never be paid, which is a silent zero, and a
    // rule nobody wrote would be the tool playing the deck.
    let out = run_tutor("hand-61.txt", "hand-61-no-list.criteria.toml");
    assert!(!out.status.success(), "should refuse");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("Artificer's Intuition")
            && stderr.contains("to activate it")
            && stderr.contains("[discard]")
            && !stderr.contains("when the line casts it"),
        "{stderr}"
    );
}

#[test]
fn a_tie_in_what_pays_for_an_activation_is_priced_every_way_it_can_fall() {
    // One [discard] entry names the Shredder and the Map alike, so the two
    // are the same to the pilot and each is discarded as often as the other.
    // Some artifact card is discarded by turn 4 whenever Intuition is among
    // the first ten cards and so is one of the two:
    // (10/13)(1 - (3·2)/(12·11)) = 105/143.
    let (json, _) = run_tutor_json("hand-61-tie.txt", "hand-61-tie.criteria.toml", &[]);
    assert_eq!(
        percent(&json, "an artifact card in the graveyard by turn 4"),
        73.43
    );
    assert_eq!(
        percent(&json, "Codex Shredder in the graveyard by turn 4"),
        percent(&json, "Expedition Map in the graveyard by turn 4"),
    );
    // Each, 801/1430 (checker/test_intuition.py, over every order): more
    // than half the either-row, because Intuition is activated again on a
    // later turn while an artifact card the list names is still in hand.
    assert_eq!(
        percent(&json, "Codex Shredder in the graveyard by turn 4"),
        56.01
    );
}

#[test]
fn a_discard_in_an_activations_cost_the_sampler_plays_agrees_with_the_enumeration() {
    for (deck, file) in [
        ("hand-61.txt", "hand-61-on.criteria.toml"),
        ("hand-61.txt", "hand-61-unlisted.criteria.toml"),
        ("hand-61-tie.txt", "hand-61-tie.criteria.toml"),
    ] {
        let (exact, _) = run_tutor_json(deck, file, &[]);
        let (sampled, _) = run_tutor_json(deck, file, &["--simulate", "--trials", "20000"]);
        for criterion in exact["criteria"].as_array().unwrap() {
            let name = criterion["name"].as_str().unwrap();
            assert!(
                (percent(&exact, name) - percent(&sampled, name)).abs() < 1.0,
                "{file}, {name}: {} exact against {} sampled",
                percent(&exact, name),
                percent(&sampled, name)
            );
        }
    }
}

#[test]
fn an_activation_on_a_creature_or_a_land_is_refused_by_name() {
    // ADR-0019: a creature's {T} waits out summoning sickness, and a land's
    // ability is paid out of the drop; neither is a tutor it builds.
    let out = run_tutor("hand-tutor.txt", "activate-creature.criteria.toml");
    assert!(!out.status.success(), "should refuse");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("Trinket Mage, which is a creature") && stderr.contains("summoning"),
        "{stderr}"
    );
    let out = run_tutor("hand-42.txt", "activate-land.criteria.toml");
    assert!(!out.status.success(), "should refuse");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("Urza's Saga, which is a land") && stderr.contains("Inventors' Fair"),
        "{stderr}"
    );
}

// --- delayed effects --------------------------------------------------------

fn run_saga(criteria: &str, flags: &[&str]) -> serde_json::Value {
    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture("hand-saga.txt"))
        .arg(fixture(criteria))
        .arg("--index")
        .arg(fixture("tutor-index.jsonl"))
        .args(flags)
        .output()
        .expect("binary should run");
    assert!(
        out.status.success(),
        "{criteria} {flags:?} should run: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("stdout should be JSON")
}

#[test]
fn urzas_saga_fetches_on_its_third_chapter_and_the_numbers_are_checkable_by_hand() {
    // Sixteen cards: one Urza's Saga, one Lantern of Insight, four Islands and
    // ten Bolts, the Saga played the moment it is held. Chapter III resolves
    // after the draw step two turns later, and finds the Lantern if the
    // library still holds it. So "the Lantern is on the battlefield by turn 3"
    // on the play is the Saga in the opening seven and the Lantern not among
    // the first nine cards: 7/16 x 7/15 = 20.42%. By turn 5 two more drops can
    // set it up — the Saga eighth with the Lantern past the tenth, the Saga
    // ninth with it past the eleventh — for (49 + 6 + 5)/240 = 25.00%.
    let play = run_saga("saga-on.criteria.toml", &[]);
    assert_eq!(
        percent(&play, "Lantern on the battlefield by turn 3"),
        20.42
    );
    assert_eq!(percent(&play, "Lantern on the battlefield by turn 5"), 25.0);
    // Sacrificed after chapter III: on the battlefield on turn 5 only if it
    // was played on turn 4 or 5, which on the play is it being the 10th or
    // 11th card, 2/16.
    assert_eq!(percent(&play, "Saga on the battlefield on turn 5"), 12.5);
    // On the draw every turn has seen one card more: 8/16 x 6/15, then
    // (48 + 5 + 4)/240.
    let draw = run_saga("saga-on.criteria.toml", &["--draw"]);
    assert_eq!(percent(&draw, "Lantern on the battlefield by turn 3"), 20.0);
    assert_eq!(
        percent(&draw, "Lantern on the battlefield by turn 5"),
        23.75
    );

    // And the run says the effect waited, and what it cost.
    let effect = &play["effects"][0];
    assert_eq!(effect["after"], 2);
    assert_eq!(effect["sacrifice"], true);
    assert_eq!(effect["to"], "battlefield");
}

#[test]
fn the_saga_route_written_as_clauses_agrees_with_the_saga_declared() {
    // The seam lantern.criteria.toml stands on. Its fourth route is written
    // with no effect at all — the Saga in play by turn t, the Lantern still in
    // the library on turn t+2 — because a declared land drop would change what
    // its other routes read. That phrasing and the declared effect are two
    // routes to one number, and here they have to be the same number exactly,
    // in both seats.
    for flags in [&[][..], &["--draw"][..]] {
        let declared = run_saga("saga-on.criteria.toml", flags);
        let clauses = run_saga("saga-gates.criteria.toml", flags);
        let name = "Lantern on the battlefield by turn 5";
        assert_eq!(
            percent(&declared, name),
            percent(&clauses, name),
            "{flags:?}"
        );
    }
}

#[test]
fn a_delayed_fetch_agrees_with_the_sampler() {
    // The third level of agreement, through the real binary: what the exact
    // walk says a Saga does is what the sampled one says, to within the
    // sampler's own error.
    let exact = run_saga("saga-on.criteria.toml", &[]);
    let sampled = run_saga(
        "saga-on.criteria.toml",
        &["--simulate", "--trials", "200000", "--seed", "5"],
    );
    for name in [
        "Lantern on the battlefield by turn 3",
        "Lantern on the battlefield by turn 5",
        "Saga on the battlefield on turn 5",
    ] {
        let p = percent(&exact, name) / 100.0;
        let se = (p * (1.0 - p) / 200_000.0).sqrt() * 100.0;
        let diff = (percent(&sampled, name) - percent(&exact, name)).abs();
        assert!(diff < 4.0 * se + 0.01, "{name}: {diff} against {se}");
    }
}

#[test]
fn a_battlefield_question_about_a_spell_opens_only_where_a_saga_can_put_it() {
    // Without the chapter declared nothing in the run puts a Lantern onto the
    // battlefield, so the question is the old refusal, word for word.
    let out = run_tutor("hand-saga.txt", "saga-off.criteria.toml");
    assert!(!out.status.success(), "should refuse");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("only answerable for lands") && stderr.contains("Lantern of Insight"),
        "{stderr}"
    );
    // And a chapter asked to find a land is refused the other way round: that
    // land did not arrive on a land drop, so what it taps for is unknown.
    let out = run_tutor("hand-saga.txt", "saga-fetch-land.criteria.toml");
    assert!(!out.status.success(), "should refuse");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("matches 5 lands") && stderr.contains("-t:land"),
        "{stderr}"
    );
}

// --- the committed decks ----------------------------------------------------

/// A file under the workspace's `decks/`, which a clone can reproduce every
/// number in: the index beside the lists carries all ten oracle tags.
fn deck_file(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../decks")
        .join(name)
}

/// `parse` is what other tools shell out to for "what is this decklist", so it
/// has to read a `.deck.toml` too, or they can only see decks pasted out of
/// Archidekt and never the ones kept in git.
#[test]
fn parse_reads_a_deck_toml_by_naming_its_printings() {
    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("parse")
        .arg(deck_file("lantern.deck.toml"))
        .arg("--index")
        .arg(deck_file("index.jsonl"))
        .output()
        .expect("binary should run");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let lines: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let lines = lines.as_array().unwrap();
    let total: u64 = lines.iter().map(|l| l["qty"].as_u64().unwrap()).sum();
    assert_eq!(total, 100);
    let commanders: Vec<&str> = lines
        .iter()
        .filter(|l| l["commander"] == true)
        .map(|l| l["name"].as_str().unwrap())
        .collect();
    assert_eq!(commanders, ["Rashmi and Ragavan"]);
    assert!(lines
        .iter()
        .any(|l| l["name"] == "Bala Ged Recovery // Bala Ged Sanctuary"));
}

fn run_lantern(criteria: &str, flags: &[&str]) -> serde_json::Value {
    run_lantern_with(deck_file(criteria), flags)
}

/// `decks/lantern.deck.toml` against any criteria file, a fixture included.
fn run_lantern_with(criteria: PathBuf, flags: &[&str]) -> serde_json::Value {
    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(deck_file("lantern.deck.toml"))
        .arg(&criteria)
        .arg("--index")
        .arg(deck_file("index.jsonl"))
        .args(flags)
        .output()
        .expect("binary should run");
    // A failed bound says so with the exit code; a run that could not answer
    // at all prints no JSON, which is what is checked here.
    serde_json::from_slice(&out.stdout).unwrap_or_else(|_| {
        panic!(
            "{} {flags:?} should answer: {}",
            criteria.display(),
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

#[test]
fn the_lantern_decks_saga_route_is_the_same_number_both_ways() {
    // Route C on the real list, two ways. The route file declares Urza's
    // Saga's third chapter as an effect; `saga-gates.criteria.toml` writes the
    // same route as clauses with no effect and no land drop declared — the
    // Saga in play by turn t, the Lantern still in the library on turn t+2 —
    // which is how lantern.criteria.toml asked it until the north star became
    // one line (#100). Two runs, one number, and it is checkable by hand: one
    // Saga and one Lantern in 99, so on the play
    // (7 x 90 + 89 + 88) / (99 x 98) = 8.32%, and on the draw
    // (8 x 89 + 88 + 87) / (99 x 98) = 9.14%.
    let declared = "Lantern put onto the battlefield by Urza's Saga, turn 5";
    let clauses = "Lantern on the battlefield by turn 5";
    let find = |json: &serde_json::Value, name: &str| {
        json["criteria"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == name)
            .unwrap()
            .clone()
    };
    for (flags, expected) in [(&[][..], 8.32), (&["--draw"][..], 9.14)] {
        let route = run_lantern("lantern-route-c.criteria.toml", flags);
        assert_eq!(percent(&route, declared), expected, "{flags:?}");
        let gates = run_lantern_with(fixture("saga-gates.criteria.toml"), flags);
        assert_eq!(
            find(&gates, clauses)["probability"],
            find(&route, declared)["probability"],
            "the clause phrasing and the declared effect disagree, {flags:?}"
        );
        // And it is exact: a route with no mana in it is narrow enough to walk.
        assert_eq!(find(&gates, clauses)["method"], "exact", "{flags:?}");
    }
}

// --- closed-form anchors on the committed decks (#76) --------------------------

/// One plain question and its answer on each seat, as a fraction reduced by
/// hand outside the engine: `(numerator, denominator)`.
struct Anchor {
    name: &'static str,
    play: (u64, u64),
    draw: (u64, u64),
}

/// The engine is exact but the report rounds `probability` to six places, so
/// the closed form is rounded the same way and then compared to 1e-9: every
/// digit the CLI prints is pinned, and none it does not print is claimed.
fn assert_anchored(deck: &str, criteria: &str, anchors: &[Anchor]) {
    for draw in [false, true] {
        let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
            .arg("test")
            .arg(deck_file(deck))
            .arg(fixture(criteria))
            .arg("--index")
            .arg(deck_file("index.jsonl"))
            .args(draw.then_some("--draw"))
            .output()
            .expect("binary should run");
        assert!(
            out.status.success(),
            "{deck} should answer: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(json["on_the_draw"], draw);
        for a in anchors {
            let c = json["criteria"]
                .as_array()
                .unwrap()
                .iter()
                .find(|c| c["name"] == a.name)
                .unwrap_or_else(|| panic!("no criterion named {}", a.name));
            assert_eq!(c["method"], "exact", "{deck} {}", a.name);
            let (num, den) = if draw { a.draw } else { a.play };
            let exact = num as f64 / den as f64;
            let printed = (exact * 1e6).round() / 1e6;
            let got = c["probability"].as_f64().unwrap();
            assert!(
                (got - printed).abs() < 1e-9,
                "{deck} {} draw={draw}: engine {got}, closed form {num}/{den} = {exact}",
                a.name
            );
        }
    }
}

/// The count the report gives a query, which is a population fact the anchors
/// below were derived from and so is asserted rather than assumed.
fn query_cards(deck: &str, criteria: &str, query: &str) -> u64 {
    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(deck_file(deck))
        .arg(fixture(criteria))
        .arg("--index")
        .arg(deck_file("index.jsonl"))
        .output()
        .expect("binary should run");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    json["queries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|q| q["query"] == query)
        .unwrap_or_else(|| panic!("no query {query}"))["cards"]
        .as_u64()
        .unwrap()
}

// Every value below is hypergeometric and was computed as an exact rational
// with Python's `fractions` and `math.comb`, never by this engine:
//
//   P(X = k)  = C(K, k) C(N-K, n-k) / C(N, n)
//   P(X >= m) = 1 - sum_{k<m} P(X = k)
//
// N is the library, K the cards matching the query, n the cards seen. Turn 0
// is the opening seven on both seats. By turn t >= 1 the play has seen
// 7 + (t - 1) cards, because its first turn draws nothing, and the draw has
// seen 7 + t. So turn 3 is 9 / 10 and turn 5 is 11 / 12. No [mulligan] is
// declared, so every seven is kept.
//
// Population facts were derived from the decklist and decks/index.jsonl by a
// separate script: sum the quantities, drop the `Commander{top}` card, look
// each name up (an MDFC under its front name) and read `type_line` per face.

#[test]
fn the_lantern_deck_answers_plain_questions_in_closed_form() {
    // decks/lantern.deck.toml: 100 cards, commander Rashmi and Ragavan, so N = 99.
    //   name:"Lantern of Insight"         K = 1
    //   cat:"Tutor Package"               K = 11 (the owner's category)
    //   t:land                            K = 40: 32 cards whose front face is
    //     a land, plus seven MDFCs with a land back and Search for Azcanta,
    //     because `t:land` reads every face as Scryfall's does
    //   t:land -is:mdfc -is:transform     K = 32, the front-face lands
    let deck = "lantern.deck.toml";
    let file = "anchors-lantern.criteria.toml";
    for (query, k) in [
        ("name:\"Lantern of Insight\"", 1),
        ("cat:\"Tutor Package\"", 11),
        ("t:land", 40),
        ("t:land -is:mdfc -is:transform", 32),
    ] {
        assert_eq!(query_cards(deck, file, query), k, "{query}");
    }
    assert_anchored(
        deck,
        file,
        &[
            // One copy in N = 99: P(seen by n) = n / 99.
            //   play n = 11: 11/99 = 1/9  = 0.111111...
            //   draw n = 12: 12/99 = 4/33 = 0.121212...
            Anchor {
                name: "Lantern of Insight seen by turn 5",
                play: (1, 9),
                draw: (4, 33),
            },
            // 1 - C(88, n) / C(99, n), K = 11.
            //   play n = 9:  26356376941/39341612401 = 0.669936368...
            //   draw n = 10: 27943461275/39341612401 = 0.710277479...
            Anchor {
                name: "a Tutor Package card seen by turn 3",
                play: (26_356_376_941, 39_341_612_401),
                draw: (27_943_461_275, 39_341_612_401),
            },
            // C(40, 3) C(59, 4) / C(99, 7), n = 7 on both seats.
            //   4226170/13991571 = 0.302051142...
            Anchor {
                name: "exactly three t:land in the opener",
                play: (4_226_170, 13_991_571),
                draw: (4_226_170, 13_991_571),
            },
            // 1 - sum_{k<3} C(32, k) C(67, n-k) / C(99, n).
            //   play n = 9:  8444879/13945981  = 0.605542127...
            //   draw n = 10: 67222761/97621867 = 0.688603517...
            Anchor {
                name: "three playable lands seen by turn 3",
                play: (8_444_879, 13_945_981),
                draw: (67_222_761, 97_621_867),
            },
        ],
    );
}

#[test]
fn the_loam_deck_answers_plain_questions_in_closed_form() {
    // decks/loam.deck.toml: 99 cards (the tokens were dropped), commander
    // Borborygmos and Fblthp, so N = 98.
    //   name:"Life from the Loam"         K = 1
    //   cat:"Discard Outlet - Hand"       K = 22 in the library; the commander
    //     carries the category too and is not counted, being outside it
    //   t:land                            K = 44: 32 nonbasic entries and 12
    //     basics (5 Forest, 3 Island, 4 Mountain); no MDFCs, so every face
    //     reading agrees
    let deck = "loam.deck.toml";
    let file = "anchors-loam.criteria.toml";
    for (query, k) in [
        ("name:\"Life from the Loam\"", 1),
        ("cat:\"Discard Outlet - Hand\"", 22),
        ("t:land", 44),
    ] {
        assert_eq!(query_cards(deck, file, query), k, "{query}");
    }
    assert_anchored(
        deck,
        file,
        &[
            // One copy in N = 98: P(seen by n) = n / 98.
            //   play n = 11: 11/98        = 0.112244...
            //   draw n = 12: 12/98 = 6/49 = 0.122448...
            Anchor {
                name: "Life from the Loam seen by turn 5",
                play: (11, 98),
                draw: (6, 49),
            },
            // 1 - C(76, n) / C(98, n), K = 22.
            //   play n = 9:  163752611/180053146     = 0.909468202...
            //   draw n = 10: 14932594149/16024729994 = 0.931846849...
            Anchor {
                name: "a Discard Outlet - Hand card seen by turn 3",
                play: (163_752_611, 180_053_146),
                draw: (14_932_594_149, 16_024_729_994),
            },
            // C(44, 3) C(54, 4) / C(98, 7), n = 7 on both seats.
            //   149586723/494086184 = 0.302754313...
            Anchor {
                name: "exactly three lands in the opener",
                play: (149_586_723, 494_086_184),
                draw: (149_586_723, 494_086_184),
            },
            // 1 - sum_{k<3} C(44, k) C(54, n-k) / C(98, n).
            //   play n = 9:  106360199/123521546 = 0.861065963...
            //   draw n = 10: 213156977/233902502 = 0.911306956...
            Anchor {
                name: "three lands seen by turn 3",
                play: (106_360_199, 123_521_546),
                draw: (213_156_977, 233_902_502),
            },
        ],
    );
}

// --- silly decks, one card apart ----------------------------------------------
//
// A hundred cards, almost all of them Islands, and one question asked of every
// deck: is Lantern of Insight on the battlefield. Each deck is a neighbour of
// another plus or minus one card, so each test is a claim about how the answer
// moves when one thing changes — and every number is closed-form, because with
// that many lands the mana is never the question and only positions in the
// shuffle are.
//
// The rules the arithmetic needs, and nothing else:
//
// - By turn T you have seen 6 + T cards on the play (7 on turn 0) and 7 + T on
//   the draw. With 90-odd Islands every hand has a land, so a Lantern is cast
//   the turn it is drawn.
// - Urza's Saga is played the turn it is drawn (turn 1 at the earliest), and
//   chapter III fires two turns later, after that turn's draw. So for the Saga
//   to put the Lantern down by turn T it has to be drawn by turn T - 2 — by
//   turn 3 for the turn-5 clock — and a Lantern it could find is one you have
//   not drawn by turn T anyway, or you would have cast it.
//
// So with L Lanterns and S Sagas in N = 100, a = seen(T) and b = seen(T - 2):
//
//   P(in play by T) = P(a Lantern in the first a)
//                   + P(no Lantern in the first a) x P(a Saga in the first b | that)
//
// and "given no Lantern in the first a" makes the first b a uniform draw from
// the N - L other cards. Every expected value below is this formula; it was
// also checked against a brute force over every position the special cards
// can take.

fn choose(n: u64, k: u64) -> f64 {
    (0..k).fold(1.0, |acc, i| acc * (n - i) as f64 / (i + 1) as f64)
}

fn seen(turn: u64, draw: bool) -> u64 {
    match (draw, turn) {
        (true, t) => 7 + t,
        (false, 0) => 7,
        (false, t) => 6 + t,
    }
}

/// The closed form above.
fn lantern_in_play(lanterns: u64, sagas: u64, turn: u64, draw: bool) -> f64 {
    if lanterns == 0 {
        return 0.0;
    }
    let n = 100;
    let (a, b) = (seen(turn, draw), seen(turn - 2, draw));
    let none_drawn = choose(n - lanterns, a) / choose(n, a);
    let saga_in_time = 1.0 - choose(n - lanterns - sagas, b) / choose(n - lanterns, b);
    (1.0 - none_drawn) + none_drawn * saga_in_time
}

fn run_silly(deck: &str, draw: bool) -> serde_json::Value {
    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture(&format!("silly/{deck}.txt")))
        .arg(fixture("silly/lantern-in-play.criteria.toml"))
        .arg("--index")
        .arg(fixture("tutor-index.jsonl"))
        .args(draw.then_some("--draw"))
        .output()
        .expect("binary should run");
    assert!(
        out.status.success(),
        "{deck} should run: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("stdout should be JSON")
}

/// The unrounded probability, which the report carries to six places.
fn probability(json: &serde_json::Value, name: &str) -> f64 {
    json["criteria"]
        .as_array()
        .expect("criteria array")
        .iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("no criterion named {name}"))["probability"]
        .as_f64()
        .expect("probability is a number")
}

fn assert_close(got: f64, expected: f64, what: &str) {
    assert!(
        (got - expected).abs() < 1e-6,
        "{what}: the engine said {got}, the arithmetic says {expected}"
    );
}

const BY_3: &str = "Lantern in play by turn 3";
const BY_5: &str = "Lantern in play by turn 5";
const CAST_5: &str = "Lantern cast by turn 5";

#[test]
fn every_silly_deck_matches_its_closed_form_in_both_seats() {
    for (deck, lanterns, sagas) in [
        ("one-lantern", 1, 0),
        ("two-lanterns", 2, 0),
        ("lantern-and-saga", 1, 1),
        ("saga-no-lantern", 0, 1),
        ("two-lanterns-and-saga", 2, 1),
        ("lantern-two-sagas", 1, 2),
    ] {
        for draw in [false, true] {
            let json = run_silly(deck, draw);
            let what = |q: &str| format!("{deck}, {q}, draw={draw}");
            assert_close(
                probability(&json, BY_3),
                lantern_in_play(lanterns, sagas, 3, draw),
                &what(BY_3),
            );
            assert_close(
                probability(&json, BY_5),
                lantern_in_play(lanterns, sagas, 5, draw),
                &what(BY_5),
            );
            // With no Saga, casting it is the only way there, so the two
            // numbers are one. With a Saga they are not, and a test below
            // says by how much.
            if sagas == 0 {
                assert_close(
                    probability(&json, CAST_5),
                    probability(&json, BY_5),
                    &what(CAST_5),
                );
            }
        }
    }
}

#[test]
fn one_lantern_in_a_hundred_is_the_share_of_the_deck_you_have_seen() {
    // The baseline everything else is one card away from. Turn 5 on the play
    // has seen 11 cards and on the draw 12, so the one Lantern is in play on
    // 11 and 12 games in a hundred — and cast on exactly the same ones,
    // because there is no other way for it to get there.
    let play = run_silly("one-lantern", false);
    assert_close(probability(&play, BY_5), 11.0 / 100.0, "play");
    assert_close(probability(&play, CAST_5), 11.0 / 100.0, "cast, play");
    let draw = run_silly("one-lantern", true);
    assert_close(probability(&draw, BY_5), 12.0 / 100.0, "draw");
}

#[test]
fn a_second_lantern_beats_a_saga_because_the_saga_has_a_clock() {
    // Two decks, each one Island away from the baseline, and the Island went
    // to a different card.
    //
    // A second Lantern: at least one of two in the first 11. Neither is
    //   C(98, 11)/C(100, 11) = (89 x 88)/(100 x 99) = 7832/9900,
    // so at least one is 2068/9900 = 20.89%.
    // Urza's Saga: the Lantern in the first 11, or not and the Saga in the
    // first 9 — drawn by turn 3, or chapter III lands after turn 5:
    //   11/100 + (89/100)(9/99) = 1890/9900 = 19.09%.
    //
    // Same one card added, and the Saga is worth 1.8 points less, because it
    // only counts if it is one of the first 9 cards rather than the first 11.
    let two = probability(&run_silly("two-lanterns", false), BY_5);
    let saga = probability(&run_silly("lantern-and-saga", false), BY_5);
    assert_close(two, 2068.0 / 9900.0, "two Lanterns");
    assert_close(saga, 1890.0 / 9900.0, "Lantern and Saga");
    assert!(two > saga, "{two} against {saga}");
}

#[test]
fn a_saga_drawn_on_turn_four_is_too_late_for_turn_five() {
    // The clock, pinned. Lantern plus Saga, asked by turn 3 rather than 5: now
    // the Saga has to be in the opening seven (played turn 1, chapter III turn
    // 3), and the Lantern outside the first 9:
    //   9/100 + (91/100)(7/99) = (891 + 637)/9900 = 15.43%.
    let json = run_silly("lantern-and-saga", false);
    assert_close(probability(&json, BY_3), 1528.0 / 9900.0, "by turn 3");
    // And what the Saga adds by turn 5 is exactly the Sagas drawn in time:
    // the 9-card window, not the 11-card one.
    let with = probability(&json, BY_5);
    let without = probability(&run_silly("one-lantern", false), BY_5);
    assert_close(
        with - without,
        (89.0 / 100.0) * (9.0 / 99.0),
        "the Saga's share",
    );
}

#[test]
fn a_saga_can_take_the_lantern_you_were_about_to_draw() {
    // Add a Saga and the Lantern is in play more often — and *cast* less
    // often, which is right, and which this test was first written asserting
    // could not happen. When chapter III puts the Lantern onto the battlefield
    // it is out of the library, so the draw that would have brought it to
    // your hand never does, and it is never cast.
    //
    // On the play, the games that happens by turn 5: the Saga in the opening
    // seven (chapter III on turn 3, 9 cards seen) with the Lantern 10th or
    // 11th, 7 x 2; or the Saga 8th (chapter III on turn 4, 10 seen) with the
    // Lantern 11th, 1 x 1. A Saga 9th fires on turn 5 after all 11 cards are
    // seen, and takes nothing that was coming. So cast falls from 11/100 by
    // exactly 15/9900. On the draw every window is one card later: 8 x 2 + 1,
    // so 12/100 less 17/9900.
    for (draw, base, taken) in [(false, 11.0, 15.0), (true, 12.0, 17.0)] {
        let without = run_silly("one-lantern", draw);
        let with = run_silly("lantern-and-saga", draw);
        assert_close(probability(&without, CAST_5), base / 100.0, "no Saga");
        assert_close(
            probability(&with, CAST_5),
            base / 100.0 - taken / 9900.0,
            &format!("cast beside a Saga, draw={draw}"),
        );
        assert!(probability(&with, BY_5) > probability(&without, BY_5));
    }
}

#[test]
fn a_saga_with_nothing_to_find_and_a_lantern_with_nothing_to_pay_are_both_zero() {
    // Take the Lantern out and the Saga still ticks to chapter III every game
    // it is drawn — and finds nothing, so nothing arrives.
    let empty = run_silly("saga-no-lantern", false);
    assert_eq!(probability(&empty, BY_5), 0.0);
    // Take the lands out instead and the Lantern is drawn on 11 games in a
    // hundred, exactly as often as with 99 Islands, and never cast: nothing
    // pays its {1}. This is the mana gate, on the least subtle deck possible.
    let broke = run_silly("lantern-no-lands", false);
    assert_eq!(probability(&broke, BY_5), 0.0);
    assert_eq!(probability(&broke, CAST_5), 0.0);
}

#[test]
fn a_second_saga_is_worth_less_than_the_first() {
    // Both Sagas are hunting the same one Lantern, so the second only adds the
    // games where the first was not drawn in time. First Saga: 19.09 against
    // the baseline's 11.00. Second: the Lantern outside the first 11, and
    // either Saga among the first 9 of the other 99 cards, where neither is
    // C(97, 9)/C(99, 9) = (90 x 89)/(99 x 98) —
    //   11/100 + (89/100)(1 - 8010/9702) = 26.52%.
    let one = probability(&run_silly("one-lantern", false), BY_5);
    let first = probability(&run_silly("lantern-and-saga", false), BY_5);
    let second = probability(&run_silly("lantern-two-sagas", false), BY_5);
    assert_close(second, lantern_in_play(1, 2, 5, false), "two Sagas");
    assert!(
        second - first < first - one,
        "the second Saga added {} and the first {}",
        second - first,
        first - one
    );
    // And a second Lantern plus a Saga beats either change alone.
    let both = probability(&run_silly("two-lanterns-and-saga", false), BY_5);
    let two = probability(&run_silly("two-lanterns", false), BY_5);
    assert!(both > two && both > first, "{both}");
}

fn run_silly_with(deck: &str, criteria: &str, draw: bool) -> serde_json::Value {
    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture(&format!("silly/{deck}.txt")))
        .arg(fixture(&format!("silly/{criteria}.criteria.toml")))
        .arg("--index")
        .arg(fixture("tutor-index.jsonl"))
        .args(draw.then_some("--draw"))
        .output()
        .expect("binary should run");
    assert!(
        out.status.success(),
        "{deck} with {criteria} should run: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("stdout should be JSON")
}

#[test]
fn ninety_nine_surveil_lands_dig_one_card_deeper_a_turn_and_cost_turn_one() {
    // 99 Undercity Sewers and one Lantern, every surveil binning whatever is
    // not the Lantern and keeping the Lantern on top. Each land drop looks at
    // the next unseen card, and either bins it or leaves it to be drawn next
    // turn, so each turn reaches two new cards rather than one: by turn t on
    // the play the Lantern is in hand if it is among the first 5 + 2t cards,
    // against 6 + t with Islands. Every Sewers enters tapped, so nothing is
    // cast on turn 1, and from turn 2 on the Lantern is cast the turn it is in
    // hand.
    //
    //                       turn 1    turn 2      turn 5
    //   99 Islands           7/100     8/100      11/100
    //   99 Sewers, binning   0         9/100      15/100
    //   99 Sewers, keeping   0         8/100      11/100
    //
    // The third row is the same lands with the routing taken out: a surveil
    // that keeps everything on top is a surveil that never looked, so all that
    // is left is the tapped land, and it costs turn 1 and nothing after.
    let rows = [
        ("one-lantern", "surveil", [7.0, 8.0, 11.0]),
        ("lantern-surveil-lands", "surveil", [0.0, 9.0, 15.0]),
        ("lantern-surveil-lands", "surveil-keep", [0.0, 8.0, 11.0]),
    ];
    for (deck, criteria, expected) in rows {
        let json = run_silly_with(deck, criteria, false);
        for (turn, hundredths) in [1, 2, 5].into_iter().zip(expected) {
            assert_close(
                probability(&json, &format!("Lantern in play by turn {turn}")),
                hundredths / 100.0,
                &format!("{deck} with {criteria}, turn {turn}"),
            );
        }
    }
    // On the draw the turn-1 draw comes before the turn-1 surveil, so every
    // window is one card later: 16/100 by turn 5 against the Islands' 12.
    let draw = run_silly_with("lantern-surveil-lands", "surveil", true);
    assert_close(
        probability(&draw, "Lantern in play by turn 5"),
        0.16,
        "draw",
    );
}

#[test]
fn a_surveil_that_keeps_the_lantern_bins_everything_else() {
    // Five land drops by turn 5, five surveils, and each one bins the land it
    // looked at — unless it was looking at the Lantern, which it keeps. The
    // surveils look at the 8th, 10th, 12th, 14th and 16th cards on the play,
    // so the Lantern is one of them on 5 games in 100: 4.95 lands binned on
    // average, and the Lantern itself never.
    for draw in [false, true] {
        let json = run_silly_with("lantern-surveil-lands", "surveil", draw);
        assert_eq!(
            probability(&json, "Lantern in the graveyard by turn 5"),
            0.0,
            "the routing keeps it"
        );
        let binned = expectation(&json, "lands binned by turn 5");
        assert!(
            (binned["mean"].as_f64().unwrap() - 4.95).abs() < 1e-9,
            "draw={draw}: {binned}"
        );
    }
}

/// Deck thinning by hand: 20 fetchlands, 1 Lantern and 79 Islands, the
/// fetchlands played first and each cracked for an Island.
///
/// Exact, by walking every combination of (fetchlands drawn, Lantern drawn,
/// Islands drawn, fetchlands played, Islands fetched). The only rule that
/// makes it thinning: a draw takes each unseen card with equal chance, and a
/// fetch takes an Island out of the unseen cards without drawing it, so every
/// later draw is out of one card fewer. Returns, for each turn up to
/// `horizon`, the chance the Lantern has been drawn and the mean Islands left
/// in the library.
fn thinning(draw: bool, fetching: bool, horizon: usize) -> Vec<(f64, f64)> {
    use std::collections::HashMap;
    const FETCH: u32 = 20;
    const ISLANDS: u32 = 79;
    let choose = |n: u32, k: u32| choose(u64::from(n), u64::from(k));
    // (fetchlands drawn, lantern drawn, islands drawn, played, fetched)
    type State = (u32, u32, u32, u32, u32);
    let mut states: HashMap<State, f64> = HashMap::new();
    for f in 0..=7 {
        for l in 0..=1 {
            if f + l > 7 {
                continue;
            }
            let i = 7 - f - l;
            let p = choose(FETCH, f) * choose(1, l) * choose(ISLANDS, i) / choose(100, 7);
            *states.entry((f, l, i, 0, 0)).or_default() += p;
        }
    }
    let mut out = Vec::new();
    for turn in 1..=horizon {
        if draw || turn >= 2 {
            let mut next: HashMap<State, f64> = HashMap::new();
            for (&(f, l, i, p, r), &pr) in &states {
                let unseen = [FETCH - f, 1 - l, ISLANDS - i - r];
                let total: u32 = unseen.iter().sum();
                for (kind, &n) in unseen.iter().enumerate() {
                    if n == 0 {
                        continue;
                    }
                    let key = (
                        f + u32::from(kind == 0),
                        l + u32::from(kind == 1),
                        i + u32::from(kind == 2),
                        p,
                        r,
                    );
                    *next.entry(key).or_default() += pr * f64::from(n) / f64::from(total);
                }
            }
            states = next;
        }
        let mut next: HashMap<State, f64> = HashMap::new();
        for (&(f, l, i, p, r), &pr) in &states {
            // One land drop, and it goes to a fetchland whenever one is held.
            let key = if f > p {
                let found = fetching && ISLANDS - i - r > 0;
                (f, l, i, p + 1, r + u32::from(found))
            } else {
                (f, l, i, p, r)
            };
            *next.entry(key).or_default() += pr;
        }
        states = next;
        let lantern = states
            .iter()
            .filter(|(k, _)| k.1 == 1)
            .map(|(_, p)| p)
            .sum();
        let islands = states
            .iter()
            .map(|(&(_, _, i, _, r), p)| p * f64::from(ISLANDS - i - r))
            .sum();
        out.push((lantern, islands));
    }
    out
}

#[test]
fn twenty_fetchlands_thin_the_deck_by_exactly_what_the_arithmetic_says() {
    // Without the fetch this is the one-Lantern deck again: by turn T on the
    // play you have seen 6 + T cards, so the Lantern is drawn on 9, 11 and 14
    // games in 100 by turns 3, 5 and 8, and 12 and 15 on the draw by 5 and 8.
    // With it, every cracked fetchland takes an Island out of the library
    // without drawing it, and each later draw is out of one card fewer.
    for draw in [false, true] {
        let none = run_silly_with("lantern-fetchlands", "fetch-none", draw);
        let thin = run_silly_with("lantern-fetchlands", "fetch-thinning", draw);
        let exact = thinning(draw, true, 8);
        let plain = thinning(draw, false, 8);
        let seen = |turn: u64| seen(turn, draw) as f64 / 100.0;
        for turn in [3, 5, 8] {
            let name = format!("Lantern drawn by turn {turn}");
            let what = format!("{name}, draw={draw}");
            assert_close(probability(&none, &name), seen(turn), &what);
            assert_close(probability(&none, &name), plain[turn as usize - 1].0, &what);
            assert_close(probability(&thin, &name), exact[turn as usize - 1].0, &what);
            assert!(
                probability(&thin, &name) > probability(&none, &name),
                "{what}"
            );
        }
        // The Islands the fetches took: 79 x 86/100 = 67.94 left on turn 8
        // on the play without fetching, and 2.80 fewer with it.
        let islands = |j: &serde_json::Value| {
            expectation(j, "Islands left in the library on turn 8")["mean"]
                .as_f64()
                .unwrap()
        };
        assert!((islands(&none) - plain[7].1).abs() < 1e-3, "draw={draw}");
        assert!((islands(&thin) - exact[7].1).abs() < 1e-3, "draw={draw}");
    }

    // How big thinning is, pinned. By turn 5 on the play it is worth 0.0653
    // of a point: 11.0653% against 11%. It cannot be worth much more, and the
    // ceiling is plain arithmetic: fetch on every turn from turn 1 and the
    // draws on turns 2 to 5 come out of 92, 90, 88 and 86 cards instead of
    // 93, 92, 91 and 90, so the Lantern is missed with chance
    //   (93/100)(91/92)(89/90)(87/88)(85/86),
    // and found on 11.112% of games. Twenty fetchlands in a hundred cards buy
    // a little over half of that ceiling, because you do not always hold one.
    let thin = probability(
        &run_silly_with("lantern-fetchlands", "fetch-thinning", false),
        "Lantern drawn by turn 5",
    );
    let ceiling =
        1.0 - (93.0 / 100.0) * (91.0 / 92.0) * (89.0 / 90.0) * (87.0 / 88.0) * (85.0 / 86.0);
    assert_close(thin, 0.110653, "thinned, by turn 5");
    assert!(thin < ceiling, "{thin} against a ceiling of {ceiling}");
}

// --- #61: a back face is not a land drop -------------------------------------

#[test]
fn ninety_nine_search_for_azcanta_is_a_deck_with_no_lands() {
    // Search for Azcanta is a {1}{U} enchantment whose land is a back face it
    // transforms into. `t:land` matches it, because Scryfall reads every face,
    // and the engine used to read the same joined type line and play it as an
    // untapped blue land drop. It is not one: 99 of them and a Lantern is a
    // deck with no land drops at all, and the Lantern is never cast.
    for draw in [false, true] {
        let json = run_silly_with("lantern-azcantas", "surveil-keep", draw);
        for turn in [1, 2, 5] {
            assert_eq!(
                probability(&json, &format!("Lantern in play by turn {turn}")),
                0.0,
                "turn {turn}, draw={draw}"
            );
        }
    }
    // And the surveil it carries — `t:land otag:surveil` in the file, and in
    // the standard library — fires on a land drop, so it claims no card that
    // is never played as one. Declared with a destination, it used to route
    // cards off a drop nobody could make.
    let json = run_silly_with("lantern-azcantas", "surveil", false);
    assert_eq!(json["effects"].as_array().expect("array").len(), 0);
}

#[test]
fn a_modal_double_faced_land_is_still_a_land_drop() {
    // The other half of the rule, and the half that must not move: you may
    // play Jwari Disruption's back face instead of casting the front, so 99
    // of them is 99 land drops. Jwari Ruins enters tapped, so this is the
    // tapped-land deck — nothing on turn 1, then the Lantern the turn it is
    // drawn: 8/100 by turn 2 and 11/100 by turn 5 on the play.
    let json = run_silly_with("lantern-mdfcs", "surveil-keep", false);
    for (turn, hundredths) in [(1, 0.0), (2, 8.0), (5, 11.0)] {
        assert_close(
            probability(&json, &format!("Lantern in play by turn {turn}")),
            hundredths / 100.0,
            &format!("turn {turn}"),
        );
    }
}

#[test]
fn a_battlefield_count_of_a_back_face_land_is_refused_and_says_why() {
    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture("silly/lantern-azcantas.txt"))
        .arg(fixture("silly/tland-battlefield.criteria.toml"))
        .arg("--index")
        .arg(fixture("tutor-index.jsonl"))
        .output()
        .expect("binary should run");
    assert!(!out.status.success(), "should refuse");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("back face reached by transforming")
            && stderr.contains("issues/61")
            && stderr.contains("t:land -is:transform"),
        "names the case, the issue and the spelling that works: {stderr}"
    );
}

// --- #51: tokens in a decklist -----------------------------------------------

fn run_tokens(deck: &str) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture(&format!("silly/{deck}.txt")))
        .arg(fixture("silly/lantern-in-play.criteria.toml"))
        .arg("--index")
        .arg(fixture("tutor-index.jsonl"))
        .output()
        .expect("binary should run")
}

#[test]
fn tokens_marked_no_deck_are_never_looked_up() {
    // An Archidekt export files tokens under `Tokens & Extras{noDeck}`. The
    // marker says they are not in the deck, so they move no probability and
    // need not resolve: Bear, which the index has never heard of, Treasure,
    // which it holds only as a token's blank helper record, and Shapeshifter,
    // which is also a real card. The run answers exactly as 99 Islands and a
    // Lantern do.
    let out = run_tokens("tokens-nodeck");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["library_size"], 100);
    assert_close(probability(&json, BY_5), 0.11, "the Lantern, as ever");
}

#[test]
fn an_unresolvable_line_is_told_the_remedy_that_works_for_it() {
    // Three lines that cannot be run, and three different true things to say.
    // `sync` helps only the misspelled real card; it can never help a token,
    // because the index holds none — which the old message prescribed to
    // every one of them.
    let out = run_tokens("tokens-unmarked");
    assert!(!out.status.success(), "should refuse");
    let stderr = String::from_utf8_lossy(&out.stderr);
    let block = |name: &str| {
        let at = stderr
            .find(&format!("\n  {name}\n"))
            .unwrap_or_else(|| panic!("{name} is named: {stderr}"));
        stderr[at..].lines().nth(2).unwrap_or_default().to_string()
    };
    assert!(block("Islnd").contains("Check the spelling"), "{stderr}");
    assert!(block("Bear").contains("tokens are not cards"), "{stderr}");
    assert!(
        block("Treasure").contains("blank helper record"),
        "{stderr}"
    );
    assert!(
        stderr.matches("gauntlet sync").count() == 1,
        "sync is suggested for the one line it could help: {stderr}"
    );
}

#[test]
fn a_real_card_under_a_token_category_is_counted_and_said_out_loud() {
    // Shapeshifter is a token and a real card. Filed under a token category
    // without the marker, it resolves to the card and is in the library —
    // right if the list meant the card, wrong if it meant the token, and only
    // the list's owner knows which, so the run says so rather than deciding.
    let out = run_tokens("token-counted");
    assert!(out.status.success());
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["library_size"], 100);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("counted from a token category") && stderr.contains("Shapeshifter"),
        "{stderr}"
    );
}

// --- #37: a library that runs out --------------------------------------------

#[test]
fn a_library_a_fetch_can_empty_is_refused_by_both_engines_in_the_same_words() {
    // Twelve cards, and on the draw turn 5 deals all twelve. Chapter III can
    // take the Lantern out of the library first, and on those games there is
    // no twelfth card. The exact engine used to deal nothing on them, lose
    // their probability mass and fail with a message about its own sums; the
    // sampler dealt short hands and answered. Now both refuse, before either
    // runs, with the same sentence — and on the play, which draws one fewer,
    // both answer.
    let run = |flags: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gauntlet"))
            .arg("test")
            .arg(fixture("silly/saga-twelve.txt"))
            .arg(fixture("saga-on.criteria.toml"))
            .arg("--index")
            .arg(fixture("tutor-index.jsonl"))
            .args(flags)
            .output()
            .expect("binary should run")
    };
    let refusal = |out: &std::process::Output| {
        let stderr = String::from_utf8_lossy(&out.stderr).to_string();
        assert!(!out.status.success(), "should refuse: {stderr}");
        stderr
            .lines()
            .find(|l| l.contains("runs out"))
            .unwrap_or_else(|| panic!("names the reason: {stderr}"))
            .to_string()
    };
    let exact = refusal(&run(&["--draw"]));
    let sampled = refusal(&run(&["--draw", "--simulate", "--trials", "100"]));
    assert!(
        exact.contains("draws 12 cards from a library of 12, and 1 more"),
        "{exact}"
    );
    assert_eq!(
        exact.split_once("this question").map(|(_, s)| s),
        sampled.split_once("this question").map(|(_, s)| s),
        "same question, same refusal"
    );
    assert!(run(&[]).status.success(), "on the play it fits");
}

#[test]
fn every_run_says_how_close_it_came_to_the_ceiling() {
    // #52: the ceiling used to be invisible until a question crossed it. The
    // ramp deck's widest question is 108 compositions, which is nothing, and
    // the run says so before its verdict.
    let out = run("simple-ramp.criteria.toml");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains(
            "widest exact question: 108 compositions across 3 groups, under 0.01% of the \
             5,000,000 ceiling"
        ),
        "{stderr}"
    );
}

// --- [mulligan] (#7) ---------------------------------------------------------

#[test]
fn a_mulligan_is_reported_with_the_keep_your_seven_number_beside_it() {
    let out = run("mulligan.criteria.toml");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");

    // Checked by hand: 36 lands in 99, the lands go back first, keep two to
    // five, stop at five. Kept at seven is the old "keepable opener"
    // criterion's own number, because nothing has gone back yet.
    let kept: Vec<(u64, f64)> = json["mulligan"]["kept"]
        .as_array()
        .expect("kept")
        .iter()
        .map(|k| (k["cards"].as_u64().unwrap(), k["share"].as_f64().unwrap()))
        .collect();
    let want = [(7, 0.789725), (6, 0.105246), (5, 0.105029)];
    assert_eq!(kept.len(), want.len(), "{kept:?}");
    for ((cards, share), (want_cards, want_share)) in kept.iter().zip(want) {
        assert_eq!(*cards, want_cards);
        assert!((share - want_share).abs() < 1e-6, "{kept:?}");
    }
    assert_eq!(json["mulligan"]["method"], "exact");
    assert_eq!(json["mulligan"]["down_to"], 5);
    // And every enumeration says it was dealt once per hand size, because
    // that is what the mulligan costs and `compositions` is one deal.
    for enumeration in json["enumerations"].as_array().expect("enumerations") {
        assert_eq!(enumeration["deals"], 3, "{enumeration}");
    }

    // The verdict is judged on the mulligan's number, and the number had every
    // seven been kept sits beside it, labelled, from the same engine.
    let two = json["criteria"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "two lands in the hand kept")
        .expect("criterion");
    assert!((two["probability"].as_f64().unwrap() - 0.917593).abs() < 1e-6);
    assert!((two["keep_seven"].as_f64().unwrap() - 0.798529).abs() < 1e-6);
    assert_eq!(
        two["pass"], true,
        "91.76% against 90%, where 79.85% would fail"
    );

    // Turn 0 is the hand that was kept: five cards after a mulligan to five.
    let cards = json["expectations"][0]["distribution"]
        .as_array()
        .expect("distribution");
    assert!(
        (cards[5].as_f64().unwrap() - 0.105029).abs() < 1e-6,
        "{cards:?}"
    );
    assert!(
        (cards[7].as_f64().unwrap() - 0.789725).abs() < 1e-6,
        "{cards:?}"
    );

    assert!(
        stderr.contains("every number below is of the hand the mulligan"),
        "{stderr}"
    );
    assert!(stderr.contains("[keep 7: 79.85%]"), "{stderr}");
    assert!(stderr.contains("Kept at 7 cards 78.97%"), "{stderr}");
}

#[test]
fn a_mulligan_the_two_engines_have_to_agree_about() {
    let exact = run("mulligan.criteria.toml");
    let sampled = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture("simple-ramp.txt"))
        .arg(fixture("mulligan.criteria.toml"))
        .arg("--index")
        .arg(fixture("index.jsonl"))
        .arg("--simulate")
        .output()
        .expect("binary should run");
    let exact: serde_json::Value = serde_json::from_slice(&exact.stdout).expect("JSON");
    let sampled: serde_json::Value = serde_json::from_slice(&sampled.stdout).expect("JSON");
    assert_eq!(sampled["mulligan"]["method"], "sampled");
    for (e, s) in exact["criteria"]
        .as_array()
        .unwrap()
        .iter()
        .zip(sampled["criteria"].as_array().unwrap())
    {
        let se = s["standard_error"]
            .as_f64()
            .expect("a sampled figure has one");
        for key in ["probability", "keep_seven"] {
            let (e, s) = (e[key].as_f64().unwrap(), s[key].as_f64().unwrap());
            assert!(
                (e - s).abs() < 4.0 * se,
                "{key} of {}: exact {e}, sampled {s} ± {se}",
                e
            );
        }
    }
}

#[test]
fn a_run_with_no_mulligan_says_it_kept_every_seven() {
    // #7's objection to an implicit default was that it reintroduces the
    // keep-your-seven number silently. It is still the default — no file in
    // this repository moves — but it is not silent.
    let out = run("simple-ramp.criteria.toml");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("every number below keeps whatever seven it is dealt"),
        "{stderr}"
    );
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
    assert!(json.get("mulligan").is_none(), "no mulligan block: {json}");
    assert!(
        json["enumerations"][0].get("deals").is_none(),
        "one deal, and not said"
    );
    assert!(
        json["criteria"][0].get("keep_seven").is_none(),
        "and no number beside a number that is already the seven's"
    );
}

#[test]
fn a_mulligan_query_this_index_cannot_answer_is_refused_against_its_clause() {
    let out = run_with(
        "loam.txt",
        "mulligan-unfetched-tag.criteria.toml",
        "loam-index.jsonl",
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "{stderr}");
    assert!(
        stderr.contains("[mulligan]: keep clause 2, query \"otag:mill\""),
        "{stderr}"
    );
    assert!(
        out.stdout.is_empty(),
        "no JSON that could be read as an answer"
    );
}

// --- optimise (#63) ------------------------------------------------------------

#[test]
fn a_chosen_mulligan_is_played_and_says_what_it_traded() {
    let out = run("optimise.criteria.toml");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
    let optimised = &json["optimised"];
    assert_eq!(optimised["played"], true);
    assert!(json.get("mulligan").is_none(), "no declared rule");

    // Every objective criterion's number is the one the run reports for it,
    // from two computations that share nothing past the tables: the
    // optimiser's own forward pass, and the run playing its table.
    let mut score = 0.0;
    for o in optimised["objective"].as_array().expect("objective") {
        let name = o["criterion"].as_str().unwrap();
        let p = o["probability"].as_f64().unwrap();
        assert!((p - percent(&json, name) / 100.0).abs() < 1e-4, "{name}");
        assert!(p <= o["alone"].as_f64().unwrap() + 1e-9, "{name}: {o}");
        score += o["weight"].as_f64().unwrap() * p;
    }
    assert!((optimised["score"].as_f64().unwrap() - score).abs() < 1e-5);
    // Checked against the keep-your-seven number it improves on.
    assert!(percent(&json, "commander on turn 2") > 44.29 + 20.0);

    let kept: f64 = optimised["kept"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k["share"].as_f64().unwrap())
        .sum();
    assert!((kept - 1.0).abs() < 1e-5, "{kept}");
    assert_eq!(optimised["thresholds"].as_array().unwrap().len(), 2);
    // The whole table: every opener the strategy tells apart, once.
    let openers = optimised["strategy"]["openers"].as_array().unwrap();
    let dealt: f64 = openers.iter().map(|o| o["share"].as_f64().unwrap()).sum();
    assert!((dealt - 1.0).abs() < 1e-6, "{dealt}");
    assert!(openers
        .iter()
        .all(|o| o["decisions"].as_array().unwrap().len() == 3));
    for enumeration in json["enumerations"].as_array().unwrap() {
        assert_eq!(enumeration["deals"], 3, "{enumeration}");
    }

    assert!(stderr.contains("chosen for this objective"), "{stderr}");
    assert!(stderr.contains("[keep 7: 44.29%]"), "{stderr}");
    assert!(
        !stderr.contains("keeps whatever seven it is dealt"),
        "a run that plays a strategy did not keep every seven: {stderr}"
    );
}

#[test]
fn a_chosen_mulligan_the_two_engines_have_to_agree_about() {
    let exact = run("optimise.criteria.toml");
    let sampled = run_flags("optimise.criteria.toml", &["--simulate"]);
    let exact: serde_json::Value = serde_json::from_slice(&exact.stdout).expect("JSON");
    let sampled: serde_json::Value = serde_json::from_slice(&sampled.stdout).expect("JSON");
    for (e, s) in exact["criteria"]
        .as_array()
        .unwrap()
        .iter()
        .zip(sampled["criteria"].as_array().unwrap())
    {
        let se = s["standard_error"]
            .as_f64()
            .expect("a sampled figure has one");
        let (pe, ps) = (
            e["probability"].as_f64().unwrap(),
            s["probability"].as_f64().unwrap(),
        );
        assert!(
            (pe - ps).abs() < 4.0 * se,
            "{}: exact {pe}, sampled {ps} ± {se}",
            e["name"]
        );
    }
}

#[test]
fn a_chosen_mulligan_beside_a_declared_one_is_reported_not_played() {
    let beside = run("optimise-beside.criteria.toml");
    let declared = run("mulligan.criteria.toml");
    let stderr = String::from_utf8_lossy(&beside.stderr);
    assert!(beside.status.success(), "{stderr}");
    let json: serde_json::Value = serde_json::from_slice(&beside.stdout).expect("JSON");
    let optimised = &json["optimised"];
    assert_eq!(optimised["played"], false);
    assert!(
        json.get("mulligan").is_some(),
        "the declared rule is played"
    );
    let mut declared_score = 0.0;
    for o in optimised["objective"].as_array().unwrap() {
        let name = o["criterion"].as_str().unwrap();
        let d = o["declared"].as_f64().expect("the declared rule's number");
        assert!((d - percent(&json, name) / 100.0).abs() < 1e-4, "{name}");
        declared_score += o["weight"].as_f64().unwrap() * d;
    }
    assert!((optimised["score_declared"].as_f64().unwrap() - declared_score).abs() < 1e-5);
    assert!(
        optimised["score"].as_f64().unwrap() >= declared_score,
        "the best strategy is at least the declared one"
    );
    // The numbers under the declared rule are the declared rule's, whatever
    // was chosen beside them: the same file without the objective agrees.
    let declared: serde_json::Value = serde_json::from_slice(&declared.stdout).expect("JSON");
    assert!(
        (percent(&json, "turn-1 accelerant") - percent(&declared, "turn-1 accelerant")).abs()
            < 1e-9
    );
    assert!(
        stderr.contains("beside the rule declared above"),
        "{stderr}"
    );
    assert!(stderr.contains("under the declared rule"), "{stderr}");
}

#[test]
fn an_objective_the_exact_engine_cannot_enumerate_is_refused_by_name() {
    let out = run("optimise-too-wide.criteria.toml");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "{stderr}");
    assert!(
        stderr.contains("`optimise` weighs \"everything at once by turn 6, off a turn-2 land\", which is too wide"),
        "{stderr}"
    );
    assert!(
        out.stdout.is_empty(),
        "no JSON that could be read as an answer"
    );
}

#[test]
fn one_thread_and_many_print_the_same_run() {
    // End to end, over every kind of run that splits its walk: a plain file,
    // a declared mulligan and a chosen one. Byte for byte, not close.
    for criteria in [
        "simple-ramp.criteria.toml",
        "mulligan.criteria.toml",
        "optimise.criteria.toml",
    ] {
        let with = |threads: &str| {
            Command::new(env!("CARGO_BIN_EXE_gauntlet"))
                .env("GAUNTLET_THREADS", threads)
                .arg("test")
                .arg(fixture("simple-ramp.txt"))
                .arg(fixture(criteria))
                .arg("--index")
                .arg(fixture("index.jsonl"))
                .output()
                .expect("binary should run")
        };
        let (one, many) = (with("1"), with("8"));
        assert!(one.status.success(), "{criteria}");
        assert_eq!(
            one.stdout, many.stdout,
            "{criteria}: JSON differs by thread count"
        );
        assert_eq!(
            one.stderr, many.stderr,
            "{criteria}: report differs by thread count"
        );
    }
}

// --- mana sources the standard library declares (ADR-0018, #91) ---------------

/// The cards each standard-library `adds = n` entry claimed in `deck`, keyed by
/// the amount, read from the report's `effects`.
fn sources_in(deck: &str, criteria: &str) -> Vec<(u64, Vec<String>)> {
    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(deck_file(deck))
        .arg(fixture(criteria))
        .arg("--index")
        .arg(deck_file("index.jsonl"))
        .output()
        .expect("binary should run");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|_| {
        panic!(
            "{deck} should answer: {}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    json["effects"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["source"] == "the standard effect library")
        .filter_map(|e| {
            let adds = e["adds"].as_u64()?;
            let mut cards: Vec<String> = e["cards"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| c.as_str().unwrap().to_string())
                .collect();
            cards.sort();
            Some((adds, cards))
        })
        .collect()
}

#[test]
fn the_standard_library_makes_sources_of_the_rocks_and_dorks_and_nothing_else() {
    // ADR-0018 names the membership on the committed decks: Sol Ring adds two;
    // Mind Stone, Arcane Signet, the three Talismans, Birds of Paradise and
    // Elvish Mystic add one. Fellwar Stone makes a colour an opponent's land
    // could produce, and there is no opponent; Lotus Cobra's mana is a
    // landfall trigger rather than a tap. Neither is a source.
    let strings = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
    assert_eq!(
        sources_in("lantern.deck.toml", "anchors-lantern.criteria.toml"),
        vec![
            (
                1,
                strings(&[
                    "Arcane Signet",
                    "Mind Stone",
                    "Talisman of Creativity",
                    "Talisman of Curiosity",
                    "Talisman of Impulse",
                ])
            ),
            (2, strings(&["Sol Ring"])),
        ]
    );
    assert_eq!(
        sources_in("loam.deck.toml", "anchors-loam.criteria.toml"),
        vec![(1, strings(&["Birds of Paradise", "Elvish Mystic"]))]
    );
}

// --- Rocks and dorks are mana the line cast (HANDS.md hands 26 to 33) --------

/// One of hands 26 to 33, run against the rocks fixture index, whose cards are
/// the committed `decks/index.jsonl`'s records. Every one is a seven-card
/// library on the play, so the opening hand is the deck and every answer is
/// 0% or 100%. Returns the JSON and the stderr.
fn rock_hand(deck: &str, criteria: &str) -> (serde_json::Value, String) {
    let out = run_with(deck, criteria, "rocks-index.jsonl");
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    let json = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("{deck} with {criteria} printed no JSON ({e}):\n{stderr}"));
    (json, stderr)
}

#[test]
fn hand_26_sol_ring_pays_for_the_lantern_it_was_cast_before() {
    let (line, _) = rock_hand("hand-26.txt", "rocks-26.criteria.toml");
    assert_eq!(percent(&line, "Lantern cast on turn 1"), 100.0);
    assert_eq!(percent(&line, "Sol Ring cast on turn 1"), 100.0);
    assert_eq!(percent(&line, "{1} left on turn 1"), 100.0);
    // The line reversed: the Lantern takes the Island, and nothing is left
    // to pay for Sol Ring on turn 1.
    let (reversed, _) = rock_hand("hand-26.txt", "rocks-26-reversed.criteria.toml");
    assert_eq!(percent(&reversed, "Lantern cast on turn 1"), 100.0);
    assert_eq!(percent(&reversed, "Sol Ring cast on turn 1"), 0.0);
    assert_eq!(percent(&reversed, "{1} left on turn 1"), 0.0);
}

#[test]
fn hand_27_sol_ring_does_not_pay_for_itself() {
    // The pair to hand 26: the same card count and the same total mana, and
    // only the colour of the second spell differs. One joint matching over
    // {1} + {1}{U} against Island and {C}{C} says turn 1.
    let (json, _) = rock_hand("hand-27.txt", "rocks-27.criteria.toml");
    assert_eq!(percent(&json, "Memory Lapse cast on turn 1"), 0.0);
    assert_eq!(percent(&json, "Memory Lapse cast by turn 2"), 100.0);
}

#[test]
fn hand_28_the_line_is_read_again_from_the_top_once_the_pool_grows() {
    let (json, _) = rock_hand("hand-28.txt", "rocks-28.criteria.toml");
    assert_eq!(percent(&json, "Mind Stone cast on turn 1"), 100.0);
    assert_eq!(percent(&json, "{1} left on turn 1"), 100.0);
}

#[test]
fn hand_32_lotus_cobra_is_cast_and_named_as_making_no_mana() {
    let (json, stderr) = rock_hand("hand-32.txt", "rocks-32.criteria.toml");
    assert_eq!(percent(&json, "Lotus Cobra cast by turn 5"), 100.0);
    assert_eq!(percent(&json, "Borborygmos cast by turn 5"), 0.0);
    assert_eq!(
        json["casting"]["uncounted"],
        serde_json::json!(["Lotus Cobra"]),
        "{json}"
    );
    assert!(
        stderr.contains("counted as making no mana") && stderr.contains("Lotus Cobra"),
        "{stderr}"
    );
}

#[test]
fn hand_33_fellwar_stone_is_cast_and_named_as_making_no_mana() {
    let (fellwar, stderr) = rock_hand("hand-33.txt", "rocks-33.criteria.toml");
    assert_eq!(percent(&fellwar, "Trinket Mage cast by turn 5"), 0.0);
    assert_eq!(
        fellwar["casting"]["uncounted"],
        serde_json::json!(["Fellwar Stone"])
    );
    assert!(stderr.contains("Fellwar Stone"), "{stderr}");
    assert!(fellwar["casting"].get("sources").is_none(), "{fellwar}");
    // Mind Stone in its place is a source the run counts, and names.
    let (mind_stone, stderr) = rock_hand("hand-33-mind-stone.txt", "rocks-33.criteria.toml");
    assert_eq!(
        mind_stone["casting"]["sources"],
        serde_json::json!([{ "card": "Mind Stone", "adds": 1, "makes": ["{C}"], "waits": 0 }])
    );
    assert!(mind_stone["casting"].get("uncounted").is_none());
    assert!(stderr.contains("Mind Stone: adds 1"), "{stderr}");
}

#[test]
fn a_line_with_rocks_and_a_dork_agrees_in_both_engines_through_the_binary() {
    // ADR-0018 end to end: the rocks read off the card data and the effect
    // library, cast by the line, and answered once by enumerating and once
    // by dealing.
    let run = |extra: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
            .arg("test")
            .arg(fixture("rocks-deck.txt"))
            .arg(fixture("rocks-deck.criteria.toml"))
            .arg("--index")
            .arg(fixture("rocks-index.jsonl"))
            .args(extra)
            .output()
            .expect("binary should run");
        let json: serde_json::Value = serde_json::from_slice(&out.stdout)
            .unwrap_or_else(|e| panic!("no JSON ({e}): {}", String::from_utf8_lossy(&out.stderr)));
        json
    };
    let exact = run(&[]);
    let sampled = run(&["--simulate", "--trials", "40000", "--seed", "3"]);
    assert_eq!(exact["method"], "exact");
    assert_eq!(sampled["method"], "sampled");
    for name in [
        "Rashmi cast by turn 4",
        "two sources cast by turn 3",
        "Memory Lapse cast by turn 3",
        "{U} left on turn 4",
    ] {
        let (want, got) = (percent(&exact, name), percent(&sampled, name));
        assert!(want > 5.0 && want < 95.0, "{name} is worth asking: {want}");
        assert!(
            (want - got).abs() < 1.0,
            "{name}: {want} exact against {got} sampled"
        );
    }
}

#[test]
fn a_rock_makes_what_its_card_says_and_a_signet_its_commanders_colours() {
    let (signet, _) = rock_hand("signet.txt", "signet.criteria.toml");
    assert_eq!(
        signet["casting"]["sources"],
        serde_json::json!([
            { "card": "Arcane Signet", "adds": 1, "makes": ["{U}", "{R}", "{G}"], "waits": 0 },
            { "card": "Talisman of Creativity", "adds": 1, "makes": ["{U}", "{R}", "{C}"], "waits": 0 },
        ])
    );
    // No commander, no colour identity, and so no mana to make: the Signet is
    // cast and counted as making none, and the Talisman is still a source.
    let (alone, _) = rock_hand("signet-no-commander.txt", "signet.criteria.toml");
    assert_eq!(
        alone["casting"]["uncounted"],
        serde_json::json!(["Arcane Signet"])
    );
    assert_eq!(
        alone["casting"]["sources"],
        serde_json::json!([
            { "card": "Talisman of Creativity", "adds": 1, "makes": ["{U}", "{R}", "{C}"], "waits": 0 },
        ])
    );
}

// --- A spell's mill (ADR-0017 §2) -------------------------------------------

fn run_mill(deck: &str, criteria: &str, extra: &[&str]) -> serde_json::Value {
    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture(deck))
        .arg(fixture(criteria))
        .arg("--index")
        .arg(fixture("mill-index.jsonl"))
        .args(extra)
        .output()
        .expect("binary should run");
    assert!(
        out.status.success(),
        "{deck} {criteria} should answer: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn the_analysts_mill_takes_the_loam_one_time_in_three_through_the_standard_library() {
    // HANDS.md hand 19 on paper, through the binary: the file declares only
    // the line, and the standard library says the Analyst mills three. Twelve
    // cards on the play; the Analyst is cast on turn 2 exactly when it and
    // both Forests are in the top eight, C(9,5)/C(12,8) = 126/495. On those
    // deals the other nine cards fill five seen slots, three milled and one
    // left over, so the Loam is in hand 70/495, milled 42/495 and still in the
    // library 14/495.
    let json = run_mill("hand-19.txt", "analyst.criteria.toml", &[]);
    assert_eq!(json["method"], "exact");
    for (name, want) in [
        ("the Analyst cast by turn 2", 25.45),
        ("cast, and the Loam in hand on turn 2", 14.14),
        ("cast, and the Loam in the graveyard on turn 2", 8.48),
        ("cast, and the Loam still in the library on turn 2", 2.83),
    ] {
        assert_eq!(percent(&json, name), want, "{name}");
    }
    let analyst = json["effects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["match"] == r#"name:"Aftermath Analyst""#)
        .expect("the run says what the Analyst did");
    assert_eq!(analyst["mill"], 3);
    assert_eq!(analyst["live"], true);
}

#[test]
fn every_mill_route_agrees_with_the_sampler_through_the_binary() {
    // The agreement ADR-0001 asks for, at the level a user runs it: one file
    // declares Rumble's and Tilling's choice, to turn 4; the other casts Wrenn
    // and Seven, at five mana, whose mill is the standard library's, to turn
    // 5. The Analyst's is hand 19 above. The two engines answer the same files.
    for (deck, criteria) in [
        ("mill-line.txt", "mill-line.criteria.toml"),
        ("wrenn.txt", "wrenn.criteria.toml"),
    ] {
        let exact = run_mill(deck, criteria, &[]);
        assert_eq!(exact["method"], "exact", "{criteria}");
        let sampled = run_mill(deck, criteria, &["--simulate", "--trials", "40000"]);
        let names: Vec<String> = exact["criteria"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["name"].as_str().unwrap().to_string())
            .collect();
        for name in &names {
            let (e, s) = (percent(&exact, name), percent(&sampled, name));
            assert!(e > 0.5 && e < 99.5, "{name} should be a question: {e}");
            assert!((e - s).abs() < 1.0, "{name}: {e} exact against {s} sampled");
        }
    }
    // What the file chose is printed with the run, as every declared policy is.
    let exact = run_mill("mill-line.txt", "mill-line.criteria.toml", &[]);
    let rumble = exact["effects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["match"] == r#"name:"Malevolent Rumble""#)
        .expect("the run says what Rumble did");
    assert_eq!(rumble["to_hand"][0], "t:land");
    assert_eq!(rumble["keep"], 1);
    // And the Eldrazi Spawn it makes, which nothing counts as mana.
    assert_eq!(rumble["unspent"][0], "Malevolent Rumble");
}

// --- A spell's discard (ADR-0017 §3) ----------------------------------------

fn run_discard(deck: &str, criteria: &str, extra: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture(deck))
        .arg(fixture(criteria))
        .arg("--index")
        .arg(fixture("discard-index.jsonl"))
        .args(extra)
        .output()
        .expect("binary should run")
}

fn answered(out: &std::process::Output, what: &str) -> serde_json::Value {
    assert!(
        out.status.success(),
        "{what} should answer: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn a_forced_discard_with_no_list_is_refused_and_names_the_remedy() {
    // HANDS.md hand 21's third column: Frantic Search makes you discard two,
    // and which two is the pilot's. The tool does not pick.
    let out = run_discard("discard-line.txt", "discard-no-list.criteria.toml", &[]);
    assert!(!out.status.success(), "should refuse");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("Frantic Search"),
        "names the card: {stderr}"
    );
    assert!(stderr.contains("[discard]"), "names the remedy: {stderr}");
    assert!(stderr.contains("prefer"), "{stderr}");
}

#[test]
fn a_discard_that_can_take_a_land_needs_a_declared_land_drop() {
    // The discard is the second claimant on the lands in hand. Which of them
    // are in hand rather than in play is which ones were played, and a file
    // that did not say cannot say which one Ravings could bin.
    let out = run_discard(
        "discard-line.txt",
        "discard-no-land-drop.criteria.toml",
        &[],
    );
    assert!(!out.status.success(), "should refuse");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("Desperate Ravings"),
        "names the card: {stderr}"
    );
    assert!(stderr.contains("[land_drop]"), "names the remedy: {stderr}");
}

#[test]
fn a_random_or_an_optional_discard_needs_no_list() {
    // HANDS.md hands 22 and 23's last columns: the card picks, or the pilot
    // may discard nothing, so silence is an answer rather than a refusal.
    let ravings = answered(
        &run_discard("discard-line.txt", "ravings-no-list.criteria.toml", &[]),
        "Desperate Ravings with no list",
    );
    assert!(percent(&ravings, "Desperate Ravings cast by turn 3") > 10.0);
    assert!(percent(&ravings, "Loam in the graveyard by turn 3") > 0.0);
    // Borborygmos and Fblthp with no list discards nothing: the line with the
    // list bins lands, and the same line without it bins none.
    let with = answered(
        &run_discard("borborygmos.txt", "borborygmos.criteria.toml", &[]),
        "Borborygmos and Fblthp",
    );
    assert_eq!(with["method"], "exact");
    assert!(percent(&with, "a land in the graveyard on turn 5") > 10.0);
    assert_eq!(
        percent(&with, "Loam in the graveyard on turn 5"),
        0.0,
        "the card discards land cards, and the Loam is not one"
    );
}

#[test]
fn every_discard_route_agrees_with_the_sampler_through_the_binary() {
    // The agreement ADR-0001 asks for, at the level a user runs it: Frantic
    // Search, Izzet Charm and Desperate Ravings in one line, and Borborygmos
    // and Fblthp from the command zone. The two engines answer the same files.
    for (deck, criteria) in [
        ("discard-line.txt", "discard-line.criteria.toml"),
        ("borborygmos.txt", "borborygmos.criteria.toml"),
    ] {
        let exact = answered(&run_discard(deck, criteria, &[]), criteria);
        assert_eq!(exact["method"], "exact", "{criteria}");
        let sampled = answered(
            &run_discard(deck, criteria, &["--simulate", "--trials", "40000"]),
            criteria,
        );
        for c in exact["criteria"].as_array().unwrap() {
            let name = c["name"].as_str().unwrap();
            let (e, s) = (percent(&exact, name), percent(&sampled, name));
            assert!((e - s).abs() < 1.0, "{name}: {e} exact against {s} sampled");
        }
    }
}

#[test]
fn a_run_that_discarded_by_policy_says_which_policy() {
    // Every number here turned on which cards left the hand, so the list is
    // printed with the run, with what silence means and how a tie fell — and
    // the floors the run stands on: the untap read as the lands that paid,
    // and a land drawn mid-line waiting for the next drop.
    let out = run_discard("discard-line.txt", "discard-line.criteria.toml", &[]);
    let json = answered(&out, "the discard line");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("cards discarded here are decided"),
        "{stderr}"
    );
    assert!(
        stderr.contains("name:\\\"Life from the Loam\\\""),
        "names the list: {stderr}"
    );
    assert!(stderr.contains("Ties:"), "states the tie rule: {stderr}");
    assert!(stderr.contains("at random"), "{stderr}");
    assert!(
        stderr.contains("untaps"),
        "states the untap floor: {stderr}"
    );
    assert!(
        stderr.contains("waits for the next turn's land drop"),
        "states the mid-line land floor: {stderr}"
    );
    assert_eq!(
        json["discard"]["prefer"],
        serde_json::json!(["name:\"Life from the Loam\"", "t:land"])
    );
    assert!(json["discard"]["tie_break"].is_string(), "{json}");
    let frantic = json["effects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["match"] == r#"name:"Frantic Search""#)
        .expect("the run says what Frantic Search did");
    assert_eq!(frantic["draw"], 2);
    assert_eq!(frantic["discard"], 2);
    assert_eq!(frantic["untap"], 3);
    assert_eq!(frantic["live"], true);
    let ravings = json["effects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["match"] == r#"name:"Desperate Ravings""#)
        .expect("the run says what Desperate Ravings did");
    assert_eq!(ravings["at_random"], true);
    // A file that declared no list has no field at all.
    let plain = answered(
        &run_discard("discard-line.txt", "ravings-no-list.criteria.toml", &[]),
        "Ravings",
    );
    assert!(plain.get("discard").is_none(), "{plain}");
}

// --- Attack and landfall triggers mill (#89) ---------------------------------

#[test]
fn every_trigger_route_agrees_with_the_sampler_through_the_binary() {
    // Six on attack, Icetill Explorer on landfall and Lumra on entering, one
    // file each over one deck, each exact, and the sampler answering the same
    // files. The standard library says what each does; Six's file says which
    // land it keeps.
    for criteria in [
        "six.criteria.toml",
        "explorer.criteria.toml",
        "lumra.criteria.toml",
    ] {
        let exact = run_mill("triggers.txt", criteria, &[]);
        assert_eq!(exact["method"], "exact", "{criteria}");
        let sampled = run_mill(
            "triggers.txt",
            criteria,
            &["--simulate", "--trials", "40000"],
        );
        for c in exact["criteria"].as_array().unwrap() {
            let name = c["name"].as_str().unwrap();
            let (e, s) = (percent(&exact, name), percent(&sampled, name));
            assert!(e > 0.5 && e < 99.5, "{name} should be a question: {e}");
            assert!((e - s).abs() < 1.0, "{name}: {e} exact against {s} sampled");
        }
    }
}

#[test]
fn a_run_that_attacks_names_what_it_assumed_of_the_table() {
    let json = run_mill("triggers.txt", "six.criteria.toml", &[]);
    let effect = |name: &str| {
        json["effects"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| {
                e["match"]
                    .as_str()
                    .unwrap()
                    .starts_with(&format!("name:\"{name}\""))
            })
            .cloned()
            .unwrap_or_else(|| panic!("the run says what {name} did"))
    };
    let six = effect("Six");
    assert_eq!(six["on"], "attack");
    assert_eq!(six["mill"], 3);
    assert_eq!(six["to_hand"][0], "t:land");
    assert_eq!(six["live"], true);
    assert!(
        six["assumes"]
            .as_str()
            .unwrap()
            .contains("no opponent blocks it"),
        "{six}"
    );
    // The two the line does not cast here mill nothing and assume nothing.
    let explorer = effect("Icetill Explorer");
    assert_eq!(explorer["on"], "landfall");
    assert_eq!(explorer["live"], false);
    assert!(explorer.get("assumes").is_none(), "{explorer}");
    let lumra = effect("Lumra, Bellow of the Woods");
    assert_eq!(lumra["reanimate"], "t:land");
    assert_eq!(lumra["reanimate_count"], "all");
    // And the human report says it too, above the numbers.
    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture("triggers.txt"))
        .arg(fixture("six.criteria.toml"))
        .arg("--index")
        .arg(fixture("mill-index.jsonl"))
        .output()
        .expect("binary should run");
    let report = String::from_utf8_lossy(&out.stderr);
    assert!(
        report.contains("ASSUMED: it attacks every turn it can"),
        "{report}"
    );
}

/// ADR-0020. A deck that names a card only by printing needs an index that
/// carries printings to know which card it is. One that does not is refused
/// with that reason and its remedy, not reported as an unknown card, because
/// no spelling fix will help.
#[test]
fn a_deck_naming_a_printing_is_refused_against_an_index_without_printings() {
    let out = run_with(
        "printed.deck.toml",
        "kw-real.criteria.toml",
        "loam-index.jsonl",
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "{stderr}");
    assert!(stderr.contains("c21/235 by printing"), "{stderr}");
    assert!(stderr.contains("carries no printings"), "{stderr}");
    assert!(stderr.contains("gauntlet sync"), "{stderr}");
}

#[test]
fn a_file_that_asserts_nothing_says_so_instead_of_passing() {
    // It printed "PASS: 0 of 0 assertions met". Exit 0 is kept on purpose: an
    // informational criterion cannot fail, and most of decks/ is informational.
    let out = run("nothing-asserted.criteria.toml");
    assert!(out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!stderr.contains("PASS"), "stderr was: {stderr}");
    assert!(stderr.contains("NOTHING ASSERTED"), "stderr was: {stderr}");
    let json: serde_json::Value =
        serde_json::from_slice(&out.stdout).expect("stdout should be JSON");
    assert_eq!(json["asserted"], 0);
}

#[test]
fn adds_on_a_card_that_makes_no_mana_is_refused_by_name() {
    // Wood Elves, Solemn Simulacrum and Simulacrum Shaper with `adds = 1`:
    // accepted, reported as applying to three cards, and none of them became
    // a source. Trinket Mage is the same card shape in the rocks index.
    let out = run_with(
        "adds-no-mana.txt",
        "adds-no-mana.criteria.toml",
        "rocks-index.jsonl",
    );
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("declares `adds`"), "stderr was: {stderr}");
    assert!(stderr.contains("Trinket Mage"), "stderr was: {stderr}");
}

#[test]
fn a_conditional_tapland_declared_untapped_is_read_untapped_and_named() {
    // Bountiful Promenade and the other Battlebond lands enter untapped in any
    // game with two or more opponents, and shocklands when the 2 life is paid.
    // Both were always read tapped, with no way to say otherwise. Hand 7: with
    // the Fountain untapped, {1} on turn 1 needs any land in the opener, which
    // misses only the one seven of nine with neither: 35 in 36.
    let out = run_mana("hand-7.txt", "assume-untapped.criteria.toml");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!((percent(&json, "{1} payable on turn 1") - 97.22).abs() < 0.01);
    assert_eq!(
        json["declared_untapped"],
        serde_json::json!(["Hallowed Fountain"])
    );
    assert!(json.get("assumed_tapped").is_none(), "{json}");
    assert!(stderr.contains("[assume] untapped"), "{stderr}");
}

#[test]
fn a_land_that_always_enters_tapped_cannot_be_declared_untapped() {
    let out = run_mana("assume-tapland.txt", "assume-tapland.criteria.toml");
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("[assume]"), "{stderr}");
    assert!(stderr.contains("Tranquil Cove"), "{stderr}");
}

#[test]
fn natures_lore_puts_a_forest_onto_the_battlefield_that_pays_from_the_next_turn() {
    // HANDS.md hand 61. `fetch` + `to = "battlefield"` off a cast was refused
    // whenever it could find a land, so Rampant Growth, Nature's Lore and
    // Cultivate could not be modelled. Ten cards, the Lore and nine Forests,
    // on the play: the Lore is in hand by turn 2 on 8 deals in 10 and arrives
    // on turn 3 on 1 in 10. Cast on turn 2 or 3, its Forest is a fourth land
    // in play by turn 3; cast on turn 2, it eats both lands and its Forest is
    // tapped, so `{1}` is left only where it was not cast; and on turn 3 its
    // Forest pays, so `{4}` is left where it was cast on turn 2.
    let out = run_with(
        "natures-lore.txt",
        "natures-lore.criteria.toml",
        "ramp-index.jsonl",
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!((percent(&json, "four lands in play by turn 3") - 90.0).abs() < 1e-9);
    assert!((percent(&json, "{1} left on turn 2") - 20.0).abs() < 1e-9);
    assert!((percent(&json, "{4} left on turn 3") - 80.0).abs() < 1e-9);
    assert!(stderr.contains("read as entering tapped"), "{stderr}");

    // The sampler walks the same board, and agrees.
    let sampled = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture("natures-lore.txt"))
        .arg(fixture("natures-lore.criteria.toml"))
        .arg("--index")
        .arg(fixture("ramp-index.jsonl"))
        .arg("--simulate")
        .output()
        .expect("binary should run");
    let sampled: serde_json::Value = serde_json::from_slice(&sampled.stdout).unwrap();
    for name in [
        "four lands in play by turn 3",
        "{1} left on turn 2",
        "{4} left on turn 3",
    ] {
        assert!(
            (percent(&sampled, name) - percent(&json, name)).abs() < 0.5,
            "{name}: {sampled}"
        );
    }

    // And with no land drop declared there is nothing to count it against.
    let out = run_with(
        "natures-lore.txt",
        "natures-lore-no-drop.criteria.toml",
        "ramp-index.jsonl",
    );
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("[land_drop]"), "{stderr}");
}

// --- Reanimation (#140) ----------------------------------------------------

/// The JSON and the stderr of `gauntlet test` on a fixture deck and criteria
/// file of the same name, against the reanimation fixtures' index.
fn reanimate_run(deck: &str, criteria: &str, extra: &[&str]) -> (serde_json::Value, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture(deck))
        .arg(criteria)
        .arg("--index")
        .arg(fixture("reanimate-index.jsonl"))
        .args(extra)
        .output()
        .expect("binary should run");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    let json: serde_json::Value =
        serde_json::from_slice(&out.stdout).unwrap_or_else(|_| panic!("should answer: {stderr}"));
    (json, stderr)
}

#[test]
fn animate_dead_returns_a_cid_buried_alive_put_in_the_graveyard() {
    // Issue #140, on animate-dead.txt: thirteen cards on the play, the line
    // Animate Dead, then Buried Alive. Animate Dead waits for the graveyard,
    // so the Cid comes back on turn 4 where Buried Alive was among the first
    // nine cards and found one. Buried Alive shuffles, so the turn-4 draw is
    // from what it left: of the C(12, 8) = 495 sets of the other eight first
    // cards, 260 hold Animate Dead and at most two Cids, and 1 + 24 + 84 hold
    // neither it nor all three Cids, with 0, 1 or 2 Cids, leaving it one of
    // 1, 2 or 3 cards: 1 + 24/2 + 84/3 = 41.
    // * A Cid on the battlefield by turn 4: 9/13 × (260 + 41)/495 = 301/715,
    //   42.10%. Animate Dead is cast exactly then.
    // * Cids Buried Alive puts in, by turn 4: 1 a cast from the first nine,
    //   0.75 from the tenth, so (9 + 0.75)/13 = 0.75; less the one that came
    //   back, 0.3290 in the graveyard.
    let criteria = fixture("animate-dead.criteria.toml");
    let (json, stderr) = reanimate_run("animate-dead.txt", criteria.to_str().unwrap(), &[]);
    assert_eq!(json["method"], "exact", "{json}");
    assert_eq!(percent(&json, "a Cid on the battlefield by turn 4"), 42.10);
    assert_eq!(percent(&json, "Animate Dead cast by turn 4"), 42.10);
    assert_eq!(
        expectation(&json, "Cids in the graveyard on turn 4")["mean"],
        0.329
    );
    let (sampled, _) = reanimate_run(
        "animate-dead.txt",
        criteria.to_str().unwrap(),
        &["--simulate", "--trials", "40000"],
    );
    let s = percent(&sampled, "a Cid on the battlefield by turn 4");
    assert!((s - 42.10).abs() < 1.0, "the sampler agrees: {s}");
    let effect = json["effects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["match"] == "name:\"Animate Dead\"")
        .unwrap_or_else(|| panic!("{json}"));
    assert_eq!(effect["reanimate"], "t:creature");
    assert_eq!(effect["reanimate_count"], 1);
    assert_eq!(
        effect["reanimate_prefer"][0],
        "name:\"Cid, Timeless Artificer\""
    );
    // The run prints the choice, and the wait.
    assert!(
        stderr.contains("returns up to 1 card matching \"t:creature\""),
        "{stderr}"
    );
    assert!(
        stderr.contains("only while your graveyard holds a card it returns"),
        "{stderr}"
    );
}

#[test]
fn immortal_servitude_returns_every_cid_at_the_x_the_line_pays() {
    // Issue #140, on servitude.txt: twenty-one cards on the play. X is the
    // pilot's, so the line pays {4}{B}{B}{B} and the query asks for mana value
    // 4: never cast before turn 7, and on turn 7 where Buried Alive was cast
    // by turn 6 and found a Cid, and Servitude was among the thirteen cards
    // left after the search shuffled. Every Cid the search put there comes
    // back. 34.12%, all three 6.93%, by an exact tree over the shuffled
    // library written from the cards' text; the sampler agrees.
    let criteria = fixture("servitude.criteria.toml");
    let (json, stderr) = reanimate_run("servitude.txt", criteria.to_str().unwrap(), &[]);
    assert_eq!(json["method"], "exact", "{json}");
    assert_eq!(percent(&json, "a Cid on the battlefield by turn 7"), 34.12);
    assert_eq!(
        percent(&json, "all three Cids on the battlefield by turn 7"),
        6.93
    );
    assert_eq!(percent(&json, "Immortal Servitude cast by turn 6"), 0.0);
    assert_eq!(
        expectation(&json, "Cids on the battlefield on turn 7")["mean"],
        0.6444
    );
    let (sampled, _) = reanimate_run(
        "servitude.txt",
        criteria.to_str().unwrap(),
        &["--simulate", "--trials", "40000"],
    );
    let s = percent(&sampled, "a Cid on the battlefield by turn 7");
    assert!((s - 34.12).abs() < 1.0, "the sampler agrees: {s}");
    let effect = json["effects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["match"] == "name:\"Immortal Servitude\"")
        .unwrap_or_else(|| panic!("{json}"));
    assert_eq!(effect["reanimate"], "t:creature mv=4");
    assert_eq!(effect["reanimate_count"], "all");
    assert!(effect.get("reanimate_prefer").is_none(), "{effect}");
    assert!(
        stderr.contains("returns every card matching \"t:creature mv=4\""),
        "{stderr}"
    );
    assert!(stderr.contains("billed {4}{B}{B}{B}"), "{stderr}");
}

#[test]
fn a_cid_on_the_battlefield_is_refused_where_the_line_casts_no_reanimation() {
    // The same deck and question with Animate Dead out of the line: nothing
    // puts a Cid onto the battlefield, so the question is refused as it was
    // before #140 rather than answered zero.
    let source = std::fs::read_to_string(fixture("animate-dead.criteria.toml"))
        .unwrap()
        .replace(
            "prefer = ['name:\"Animate Dead\"', 'name:\"Buried Alive\"']",
            "prefer = ['name:\"Buried Alive\"']",
        );
    let dir = std::env::temp_dir().join(format!("pe-reanimate-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let criteria = dir.join("no-animate.criteria.toml");
    std::fs::write(&criteria, source).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture("animate-dead.txt"))
        .arg(&criteria)
        .arg("--index")
        .arg(fixture("reanimate-index.jsonl"))
        .output()
        .expect("binary should run");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "{stderr}");
    assert!(
        stderr.contains("is only answerable for lands")
            && stderr.contains("Cid, Timeless Artificer"),
        "{stderr}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

// --- Cycling (#136) ------------------------------------------------------------

fn cycling_run(criteria: &std::path::Path, extra: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(fixture("cycling.txt"))
        .arg(criteria)
        .arg("--index")
        .arg(fixture("cycling-index.jsonl"))
        .args(extra)
        .output()
        .expect("binary should run")
}

#[test]
fn cid_is_cycled_into_the_graveyard_and_never_cast() {
    // Issue #136, on cycling.txt: five Plains, five Islands, three Cids,
    // cycled for {W}{U} by the line that names them (HANDS.md hand 65). On
    // the play, eight cards and two drops by turn 2, and a Cid is cycled by
    // then unless the eight hold none, 45/1287, or one colour of land only,
    // which takes every Cid and five lands, 2/1287: 1240/1287, 96.35%.
    let out = cycling_run(&fixture("cycling.criteria.toml"), &[]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["method"], "exact", "{json}");
    assert_eq!(percent(&json, "a Cid in the graveyard by turn 2"), 96.35);
    assert_eq!(
        percent(&json, "every Cid in the graveyard by turn 4"),
        76.57
    );
    // Every Cid is in the graveyard or the library unless one is in hand
    // waiting for {W}{U}, and the line casts none.
    let yard = expectation(&json, "Cids in the graveyard on turn 4")["mean"]
        .as_f64()
        .unwrap();
    let library = expectation(&json, "Cids in the library on turn 4")["mean"]
        .as_f64()
        .unwrap();
    assert!(yard + library <= 3.0 && yard > 2.5, "{yard} {library}");
    // The graveyard is a zone something reaches, and the run says the line
    // cycles Cid rather than casting it.
    let zone = json["zones"]
        .as_array()
        .unwrap()
        .iter()
        .find(|z| z["zone"] == "graveyard")
        .unwrap();
    assert_eq!(zone["reachable"], true, "{json}");
    assert_eq!(json["casting"]["cycled"][0]["billed"], "{W}{U}", "{json}");
    assert_eq!(json["casting"]["cycled"][0]["printed"], "{2}{W}{U}");
    assert!(
        stderr.contains("Cycled, never cast")
            && stderr.contains("cycles it from hand for {W}{U}, instead of casting it"),
        "{stderr}"
    );
    assert!(
        !stderr.contains("nothing routes a card to the graveyard"),
        "{stderr}"
    );
    let sampled = cycling_run(
        &fixture("cycling.criteria.toml"),
        &["--simulate", "--trials", "40000"],
    );
    let sampled: serde_json::Value = serde_json::from_slice(&sampled.stdout).unwrap();
    let s = percent(&sampled, "every Cid in the graveyard by turn 4");
    assert!((s - 76.57).abs() < 1.0, "the sampler agrees: {s}");
}

#[test]
fn counting_casts_of_a_card_the_line_cycles_is_refused() {
    // The entry naming Cid cycles every copy and casts none, so a cast count
    // is zero by construction. Casting some and cycling others is not
    // modelled, and the refusal says so rather than answering 0%.
    let source = std::fs::read_to_string(fixture("cycling.criteria.toml"))
        .unwrap()
        .replace(
            "require = [{ turn = 2, query = 'name:\"Cid, Timeless Artificer\"', zone = \"graveyard\", min = 1 }]",
            "require = [{ turn = 2, cast = 't:creature', min = 1 }]",
        );
    assert!(source.contains("cast = 't:creature'"));
    let dir = std::env::temp_dir().join(format!("pe-cycling-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let criteria = dir.join("cast-cid.criteria.toml");
    std::fs::write(&criteria, source).unwrap();
    let out = cycling_run(&criteria, &[]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "{stderr}");
    assert!(
        stderr.contains("a Cid in the graveyard by turn 2: counts castings of \"t:creature\"")
            && stderr.contains("Cid, Timeless Artificer")
            && stderr.contains("issues/136"),
        "{stderr}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn landcycling_is_refused_by_name() {
    let source = std::fs::read_to_string(fixture("cycling.criteria.toml"))
        .unwrap()
        .replace("draw = 1", "fetch = ['t:plains']\nto = \"hand\"");
    let dir = std::env::temp_dir().join(format!("pe-landcycling-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let criteria = dir.join("landcycling.criteria.toml");
    std::fs::write(&criteria, source).unwrap();
    let out = cycling_run(&criteria, &[]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "{stderr}");
    assert!(
        stderr.contains("is landcycling, and it is not modelled") && stderr.contains("issues/136"),
        "{stderr}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_cycle_on_a_commander_the_line_names_is_refused() {
    // Cid is a legendary creature and can lead the deck. A commander is cast
    // from the command zone and cycled from nowhere, so an entry naming one
    // whose effect is a cycle has no reading.
    let dir = std::env::temp_dir().join(format!("pe-cycled-commander-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let deck = dir.join("cid-commander.txt");
    std::fs::write(
        &deck,
        std::fs::read_to_string(fixture("cycling.txt")).unwrap()
            + "1x Cid, Timeless Artificer [Commander{top}]\n",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("test")
        .arg(&deck)
        .arg(fixture("cycling.criteria.toml"))
        .arg("--index")
        .arg(fixture("cycling-index.jsonl"))
        .output()
        .expect("binary should run");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "{stderr}");
    assert!(
        stderr.contains(
            "cycles Cid, Timeless Artificer, which is a commander the [casting] line names"
        ) && stderr.contains("issues/136"),
        "{stderr}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// `identity` is what `scryfall check` reads its colour identity verdict
/// from, so a Rulebreaker's exception is decided here and nowhere in jq.
#[test]
fn identity_lets_in_what_a_rulebreaker_allows_and_nothing_else() {
    let out = Command::new(env!("CARGO_BIN_EXE_gauntlet"))
        .arg("identity")
        .arg(fixture("rulebreaker.txt"))
        .arg("--index")
        .arg(fixture("rulebreaker-index.jsonl"))
        .output()
        .expect("binary should run");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let standing = |name: &str| {
        report["cards"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == name)
            .unwrap_or_else(|| panic!("no line for {name}"))["standing"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert_eq!(standing("Control Magic"), "rulebreaker");
    assert_eq!(standing("Plains"), "rulebreaker");
    assert_eq!(standing("Counterspell"), "outside");
    assert_eq!(standing("Mountain"), "in_identity");
    // The identity stays the commander's; the colours the deck needs mana
    // of are what it let in.
    assert_eq!(report["identity"], "R");
    assert_eq!(report["colors"], "WUR");
    assert_eq!(report["max_size"], 100);
}
