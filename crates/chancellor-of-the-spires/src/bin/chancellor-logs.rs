//! `chancellor-logs`: the corpus of real games (README, "Real games").
//!
//! `fetch` downloads PDBot's Magic Online logs from
//! logs.pennydreadfulmagic.com into `~/.cache/chancellor/pdlogs/<id>.txt`,
//! and `coverage` reads every cached log with `chancellor_of_the_spires::log`
//! and says how many games parse whole and how many Insight reads whole,
//! and `replay` plays those games through the engine and ranks what stops
//! them (`chancellor_of_the_spires::replay`). `arena pull` copies MTG
//! Arena's own logs from the machine it runs on into
//! `~/.cache/chancellor/arena/`, one file per match, and `--arena` has
//! `coverage` and `replay` read those instead (`chancellor_of_the_spires::arena`).
//!
//! Native only: a browser build has no network or cache to fetch into.

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> anyhow::Result<()> {
    native::main()
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::collections::{BTreeSet, HashMap, HashSet};
    use std::fs;
    use std::path::PathBuf;
    use std::thread::sleep;
    use std::time::{Duration, Instant};

    use anyhow::{bail, Context, Result};
    use chancellor_of_the_spires::arena;
    use chancellor_of_the_spires::cards;
    use chancellor_of_the_spires::deck::{self, CardText};
    use chancellor_of_the_spires::game::Game;
    use chancellor_of_the_spires::log;
    use chancellor_of_the_spires::ratchet::{self, Allowed, Breach, Ended, GameEnd};
    use chancellor_of_the_spires::replay::{self as r, End};
    use chip_scryfall::bulk::BulkCard;
    use chip_scryfall::index::Index;
    use rayon::prelude::*;
    use vivisurgeons_insight::corpus;

    const SITE: &str = "https://logs.pennydreadfulmagic.com";
    const USER_AGENT: &str = concat!(
        "chancellor-logs/",
        env!("CARGO_PKG_VERSION"),
        " (Chancellor of the Spires' replay corpus; https://github.com/cramt/progress-engine)"
    );
    /// The site is one volunteer's; a request a second is the promise.
    /// The margin keeps it under that whatever the clock does.
    const GAP: Duration = Duration::from_millis(1050);

    const USAGE: &str = "usage: chancellor-logs fetch [--formats Freeform,PennyDreadful] [--max N] | chancellor-logs arena pull [--host H] | chancellor-logs arena show MATCH | chancellor-logs arena fixture MATCH --game N --states K --out PREFIX | chancellor-logs coverage [--arena | --commander] [--bulk F] [--top N] | chancellor-logs replay [--arena | --commander] [--bulk F] [--top N] [--game ID] [--finished F] [--lines F] [--json F] | chancellor-logs gate BASELINE.json AFTER.json [--allow F]... [--bulk F] | chancellor-logs milestone [--commander] [--bulk F] [--games N] | chancellor-logs card NAME... | chancellor-logs cards LIST [--json F] [--top N] [--bulk F] | chancellor-logs gate-cards BASELINE.json AFTER.json [--allow F] | chancellor-logs fixture GAME --lines K --out PREFIX";

    pub fn main() -> Result<()> {
        let args: Vec<String> = std::env::args().skip(1).collect();
        match args.first().map(String::as_str) {
            Some("fetch") => fetch(&args[1..]),
            Some("arena") => match args.get(1).map(String::as_str) {
                Some("pull") => arena_pull(&args[2..]),
                Some("show") => arena_show(&args[2..]),
                Some("fixture") => arena_fixture(&args[2..]),
                _ => bail!("{USAGE}"),
            },
            Some("coverage") => coverage(&args[1..]),
            Some("replay") => replay(&args[1..]),
            Some("gate") => gate(&args[1..]),
            Some("milestone") => milestone(&args[1..]),
            Some("card") => card(&args[1..]),
            Some("cards") => cards(&args[1..]),
            Some("gate-cards") => gate_cards(&args[1..]),
            Some("fixture") => fixture(&args[1..]),
            _ => bail!("{USAGE}"),
        }
    }

    /// Which corpus a command reads: PDBot's Magic Online logs, or the
    /// Arena matches `arena pull` keeps.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Source {
        Mtgo(Rooms),
        Arena,
    }

    /// Which of PDBot's rooms a Magic Online command reads: the
    /// two-player ones the corpus began with, or only the Commander ones
    /// (`--commander`), whose games are another milestone's and would
    /// otherwise move every two-player number.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Rooms {
        TwoPlayer,
        Commander,
    }

    impl Rooms {
        fn holds(self, m: &log::Match) -> bool {
            m.is_commander() == (self == Rooms::Commander)
        }
    }

    /// Every match of the source, read into the log's form, and how many
    /// of its files didn't read.
    fn load_matches(source: Source) -> Result<(Vec<log::Match>, usize)> {
        match source {
            Source::Mtgo(rooms) => {
                let dir = cache_dir();
                let mut out = Vec::new();
                let mut malformed = 0;
                for id in cached(&dir)? {
                    let text = fs::read(dir.join(format!("{id}.txt")))?;
                    match log::parse(&String::from_utf8_lossy(&text)) {
                        Ok(m) if rooms.holds(&m) => out.push(m),
                        Ok(_) => {}
                        Err(e) => {
                            eprintln!("{id}: {e}");
                            malformed += 1;
                        }
                    }
                }
                Ok((out, malformed))
            }
            Source::Arena => {
                let (imported, malformed) = arena_matches()?;
                Ok((imported.into_iter().map(|m| m.log).collect(), malformed))
            }
        }
    }

    fn cache_dir() -> PathBuf {
        let home = std::env::var("HOME").unwrap_or_default();
        PathBuf::from(home).join(".cache/chancellor/pdlogs")
    }

    /// Match ids with a log in the cache. Only `<digits>.txt` counts, so a
    /// half-written `.part` or a stray file is never taken for a match.
    fn cached(dir: &PathBuf) -> Result<BTreeSet<u64>> {
        let mut ids = BTreeSet::new();
        if !dir.exists() {
            return Ok(ids);
        }
        for entry in fs::read_dir(dir)? {
            let name = entry?.file_name();
            let name = name.to_string_lossy();
            if let Some(id) = name.strip_suffix(".txt").and_then(|s| s.parse().ok()) {
                ids.insert(id);
            }
        }
        Ok(ids)
    }

    /// Every request goes through here, so none can start within `GAP` of
    /// the one before.
    struct Polite {
        agent: ureq::Agent,
        last: Option<Instant>,
        requests: usize,
    }

    enum Got {
        Body(Vec<u8>),
        NotFound,
    }

    impl Polite {
        fn get(&mut self, url: &str) -> Result<Got> {
            let mut backoff = Duration::from_secs(30);
            for attempt in 0..4 {
                if let Some(last) = self.last {
                    let since = last.elapsed();
                    if since < GAP {
                        sleep(GAP - since);
                    }
                }
                self.last = Some(Instant::now());
                self.requests += 1;
                let res = self.agent.get(url).header("User-Agent", USER_AGENT).call();
                match res {
                    Ok(mut r) => {
                        return Ok(Got::Body(
                            r.body_mut()
                                .with_config()
                                .limit(64 * 1024 * 1024)
                                .read_to_vec()
                                .with_context(|| format!("reading {url}"))?,
                        ))
                    }
                    Err(ureq::Error::StatusCode(404)) => return Ok(Got::NotFound),
                    Err(e) if attempt < 3 => {
                        eprintln!("{url}: {e}; waiting {}s", backoff.as_secs());
                        sleep(backoff);
                        backoff *= 2;
                    }
                    Err(e) => return Err(e).with_context(|| format!("fetching {url}")),
                }
            }
            unreachable!("the last attempt returns")
        }
    }

    /// Match ids a listing page links, in the page's order (newest first).
    fn match_links(html: &str) -> Vec<u64> {
        let mut seen = HashSet::new();
        html.split("href=\"/match/")
            .skip(1)
            .filter_map(|rest| rest.split_once("/\"").and_then(|(id, _)| id.parse().ok()))
            .filter(|id| seen.insert(*id))
            .collect()
    }

    fn fetch(args: &[String]) -> Result<()> {
        let mut formats = vec!["Freeform".to_string(), "PennyDreadful".to_string()];
        let mut max = 3000;
        let mut it = args.iter();
        while let Some(a) = it.next() {
            match a.as_str() {
                "--formats" => {
                    formats = it
                        .next()
                        .context("--formats needs a list")?
                        .split(',')
                        .map(str::to_string)
                        .collect()
                }
                "--max" => max = it.next().context("--max needs a number")?.parse()?,
                other => bail!("unknown argument {other}\n{USAGE}"),
            }
        }
        let dir = cache_dir();
        fs::create_dir_all(&dir)?;
        let mut have = cached(&dir)?;
        let mut web = Polite {
            agent: ureq::Agent::new_with_defaults(),
            last: None,
            requests: 0,
        };
        let started = Instant::now();
        let mut fetched = 0;
        'formats: for format in &formats {
            for page in 1.. {
                if have.len() >= max {
                    break 'formats;
                }
                let url = format!("{SITE}/formats/{format}/?page={page}");
                let ids = match web.get(&url)? {
                    Got::Body(b) => match_links(&String::from_utf8_lossy(&b)),
                    Got::NotFound => Vec::new(),
                };
                if ids.is_empty() {
                    eprintln!("{format}: no matches on page {page}, done");
                    break;
                }
                for id in ids {
                    if have.len() >= max {
                        break 'formats;
                    }
                    if have.contains(&id) {
                        continue;
                    }
                    let body = match web.get(&format!("{SITE}/export/{id}/"))? {
                        Got::Body(b) => b,
                        Got::NotFound => {
                            eprintln!("{id}: no export");
                            continue;
                        }
                    };
                    let part = dir.join(format!("{id}.txt.part"));
                    fs::write(&part, &body)?;
                    fs::rename(&part, dir.join(format!("{id}.txt")))?;
                    have.insert(id);
                    fetched += 1;
                    eprintln!(
                        "{format} page {page}: {id} ({} cached, {fetched} fetched, {} requests in {:.0}s)",
                        have.len(),
                        web.requests,
                        started.elapsed().as_secs_f64()
                    );
                }
            }
        }
        eprintln!(
            "{fetched} fetched, {} cached, {} requests in {:.0}s",
            have.len(),
            web.requests,
            started.elapsed().as_secs_f64()
        );
        Ok(())
    }

    /// A line's kind: cards, players, numbers, parentheses and quotes
    /// blanked, so "alice plays [Island]." and "bob plays [Forest]." are one.
    fn shape(line: &str, players: &[String]) -> String {
        let mut s = line.to_string();
        let mut names: Vec<&String> = players.iter().collect();
        names.sort_by_key(|n| std::cmp::Reverse(n.len()));
        for n in names {
            s = s.replace(n.as_str(), "\u{1}");
        }
        let mut out = String::new();
        let mut depth = (0, 0, false);
        for ch in s.chars() {
            match ch {
                '[' => {
                    if depth.0 == 0 && depth.1 == 0 {
                        out.push_str("[C]");
                    }
                    depth.0 += 1;
                }
                ']' if depth.0 > 0 => depth.0 -= 1,
                '(' if depth.0 == 0 => {
                    if depth.1 == 0 {
                        out.push_str("(..)");
                    }
                    depth.1 += 1;
                }
                ')' if depth.1 > 0 => depth.1 -= 1,
                _ if depth.0 > 0 || depth.1 > 0 => {}
                '"' => {
                    if !depth.2 {
                        out.push_str("\"..\"");
                    }
                    depth.2 = !depth.2;
                }
                _ if depth.2 => {}
                '\u{1}' => out.push('P'),
                c if c.is_ascii_digit() => {
                    if !out.ends_with('N') {
                        out.push('N');
                    }
                }
                c => out.push(c),
            }
        }
        out
    }

    /// The line with the match's players renamed `P1`, `P2`: the report
    /// never prints a real username.
    fn anonymise(line: &str, players: &[String]) -> String {
        let mut names: Vec<(usize, &String)> = players.iter().enumerate().collect();
        names.sort_by_key(|(_, n)| std::cmp::Reverse(n.len()));
        let mut s = line.to_string();
        for (i, n) in &names {
            s = s.replace(n.as_str(), &format!("\u{1}{i}\u{1}"));
        }
        for (i, _) in &names {
            s = s.replace(&format!("\u{1}{i}\u{1}"), &format!("P{}", i + 1));
        }
        s
    }

    fn pct(a: usize, b: usize) -> String {
        if b == 0 {
            return "-".into();
        }
        format!("{:.1}%", 100.0 * a as f64 / b as f64)
    }

    /// What Insight makes of a card the logs name.
    #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
    enum Read {
        Whole,
        Broken,
        /// Not in the bulk file under that name or any face's.
        Missing,
    }

    /// The bulk file's cards by the names the logs use, and what Insight
    /// makes of each.
    struct Names {
        printed: Vec<corpus::Printed>,
        by_name: HashMap<String, usize>,
        read: HashMap<String, (String, Read)>,
    }

    impl Names {
        fn load(bulk: &str) -> Result<Names> {
            // Every card of the bulk file by its name and each face's: the
            // log names a double-faced card by the face it shows.
            let (printed, _) = corpus::read(bulk, &HashSet::new(), None)?;
            let mut by_name: HashMap<String, usize> = HashMap::new();
            for (i, p) in printed.iter().enumerate() {
                by_name.insert(p.name.clone(), i);
                for f in &p.faces {
                    by_name.entry(f.face.clone()).or_insert(i);
                }
            }
            Ok(Names {
                printed,
                by_name,
                read: HashMap::new(),
            })
        }

        /// The bulk file's name for the card the log names, and what
        /// Insight makes of it.
        fn read(&mut self, name: &str) -> (String, Read) {
            if let Some(r) = self.read.get(name) {
                return r.clone();
            }
            let r = self.resolve(name);
            self.read.insert(name.to_string(), r.clone());
            r
        }

        /// `read` without its cache, so games replaying on other threads
        /// can share one `Names`.
        fn resolve(&self, name: &str) -> (String, Read) {
            // Magic Online writes a split or double-faced card's two names
            // as "A/B" or "A && B" where Scryfall has "A // B".
            let found = self.by_name.get(name).or_else(|| {
                let joined = if name.contains(" && ") {
                    name.replace(" && ", " // ")
                } else if !name.contains(" // ") {
                    name.replace('/', " // ")
                } else {
                    name.to_string()
                };
                self.by_name.get(&joined)
            });
            let r = match found {
                None => (name.to_string(), Read::Missing),
                Some(&i) => {
                    let whole = self.printed[i]
                        .faces
                        .iter()
                        .all(|f| f.lines().iter().all(|l| l.parsed.is_ok()));
                    let r = if whole { Read::Whole } else { Read::Broken };
                    (self.printed[i].name.clone(), r)
                }
            };
            r
        }

        /// Whether the game parsed into events whole and Insight reads
        /// every card it names, tokens aside: the games `coverage` counts
        /// as both, and the ones `replay` plays.
        fn whole(&mut self, g: &log::Game) -> bool {
            g.unrecognised().next().is_none()
                && g.entries
                    .iter()
                    .flat_map(|e| e.event.cards())
                    .filter(|c| !c.is_token())
                    .all(|c| self.read(c.name()).1 == Read::Whole)
        }
    }

    /// Every card of the bulk file as the engine reads it, by its name.
    fn card_texts(bulk: &str) -> Result<HashMap<String, CardText>> {
        Ok(cards_and_lands(bulk)?.0)
    }

    /// The bulk file's cards as `card_texts`, and the lands legal in
    /// Modern, the five basics and Wastes aside, which a search in a
    /// Modern game may find though the log never names them
    /// (`replay::UnseenLand`). Penny Dreadful's legality isn't in the
    /// bulk file, so its games get none.
    fn cards_and_lands(bulk: &str) -> Result<(HashMap<String, CardText>, Vec<r::UnseenLand>)> {
        let text = fs::read_to_string(bulk).with_context(|| format!("reading {bulk}"))?;
        let records = text
            .lines()
            .filter_map(|l| facet_json::from_str::<BulkCard>(l).ok());
        let (index, _) = Index::build(records, None);
        let texts = index
            .cards
            .values()
            .map(|c| (c.name.clone(), deck::text(c)))
            .collect();
        let basics = ["Plains", "Island", "Swamp", "Mountain", "Forest", "Wastes"];
        let mut lands: Vec<r::UnseenLand> = index
            .cards
            .values()
            .filter(|c| {
                let front = c.type_line.split("//").next().unwrap_or("");
                front.split('—').next().unwrap_or("").contains("Land")
                    && !basics.contains(&c.name.as_str())
                    && c.legalities.get("modern") == Some(chip_scryfall::legality::Legality::Legal)
            })
            .map(|c| r::UnseenLand {
                name: c.name.clone(),
                makes: ["W", "U", "B", "R", "G"].map(|m| c.produces.iter().any(|p| p == m)),
            })
            .collect();
        lands.sort_by(|a, b| a.name.cmp(&b.name));
        Ok((texts, lands))
    }

    /// Whether a match was Modern: a Freeform match whose comment or
    /// Gatherling event says so.
    fn is_modern(m: &log::Match) -> bool {
        m.format == "Freeform"
            && std::iter::once(&m.comment)
                .chain(m.games.iter().flat_map(|g| &g.notes))
                .any(|t| t.to_lowercase().contains("modern"))
    }

    /// The log's turn number at entry `i`: each player's own count, as
    /// the log numbers them, and 0 before the first turn.
    fn turn_at(g: &log::Game, i: usize) -> u32 {
        g.entries
            .get(i)
            .or(g.entries.last())
            .and_then(|e| e.turn)
            .map_or(0, |t| t.number)
    }

    /// Every cached game the replay plays: it parses into events whole,
    /// Insight reads every card it names whole, and it reaches a first
    /// turn. `f` gets each replayed, going back at most `budget` times
    /// (`replay::BACKTRACKS`); `turnless` counts the games that pass the
    /// first two and not the third, and the return is how many games were
    /// read at all.
    #[allow(clippy::too_many_arguments)]
    fn each_replayed(
        source: Source,
        names: &mut Names,
        texts: &HashMap<String, CardText>,
        modern: &[r::UnseenLand],
        only: Option<&BTreeSet<u64>>,
        budget: usize,
        turnless: &mut usize,
        mut f: impl FnMut(&log::Match, &log::Game, &r::Replay, &mut Names),
    ) -> Result<usize> {
        let mut games = 0;
        let mut matches = Vec::new();
        // (match, game) of each game to replay, in the order `f` sees them.
        let mut jobs = Vec::new();
        for m in load_matches(source)?.0 {
            for (gi, g) in m.games.iter().enumerate() {
                games += 1;
                // Arena's games are few, so each is replayed whatever
                // Insight reads of it: a card it can't read is refused by
                // name at the line that needs it.
                // A Commander game is replayed to its first line the log
                // doesn't read, or the first card the engine refuses: its
                // games are few and long, and every commander-damage line
                // before the stop is a check.
                let readable = match source {
                    Source::Mtgo(Rooms::TwoPlayer) => names.whole(g),
                    Source::Mtgo(Rooms::Commander) => true,
                    Source::Arena => g.unrecognised().next().is_none(),
                };
                if only.is_some_and(|o| !o.contains(&g.id)) || !readable {
                    continue;
                }
                // An empty log, or a concession during the mulligans, is
                // nothing to replay.
                if !g
                    .entries
                    .iter()
                    .any(|e| matches!(e.event, log::Event::TurnBegins(_)))
                {
                    *turnless += 1;
                    continue;
                }
                jobs.push((matches.len(), gi));
            }
            matches.push(m);
        }
        // Each game replays alone, so they run across every core; the
        // single-threaded loop took 30 minutes of the gate at milestone 256.
        // `collect` keeps the jobs' order, so `f` and every report built
        // from it are the same as the sequential run's.
        let shared: &Names = names;
        let replays: Vec<r::Replay> = jobs
            .par_iter()
            .map(|&(mi, gi)| {
                let m = &matches[mi];
                let mut cards = |name: &str| texts.get(&shared.resolve(name).0).cloned();
                let unseen = if is_modern(m) { modern } else { &[] };
                r::replay_searching(m, &m.games[gi], &mut cards, unseen, budget)
            })
            .collect();
        for (&(mi, gi), replayed) in jobs.iter().zip(&replays) {
            f(&matches[mi], &matches[mi].games[gi], replayed, names);
        }
        Ok(games)
    }

    /// The cards a game's log names, tokens aside, by the bulk file's
    /// names.
    fn game_cards(g: &log::Game, names: &mut Names) -> BTreeSet<String> {
        g.entries
            .iter()
            .flat_map(|e| e.event.cards())
            .filter(|c| !c.is_token())
            .map(|c| names.read(c.name()).0)
            .collect()
    }

    /// Where the committed milestones live: `milestones/replay-<N>.txt` in
    /// the crate.
    fn milestones_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("milestones")
    }

    /// A fixed set of games and the cards they use, worked until every
    /// game replays to the end (README, "The milestone"). The file holds
    /// Magic Online's numeric game ids and card names, nothing of the logs
    /// themselves.
    struct Milestone {
        name: String,
        games: BTreeSet<u64>,
        cards: BTreeSet<String>,
    }

    fn read_milestones() -> Result<Vec<Milestone>> {
        let dir = milestones_dir();
        let mut out = Vec::new();
        if !dir.exists() {
            return Ok(out);
        }
        let mut paths: Vec<PathBuf> = fs::read_dir(&dir)?
            .map(|e| e.map(|e| e.path()))
            .collect::<std::io::Result<_>>()?;
        paths.sort();
        for path in paths {
            let Some(name) = path
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_suffix(".txt"))
            else {
                continue;
            };
            let text = fs::read_to_string(&path)?;
            let mut m = Milestone {
                name: name.to_string(),
                games: BTreeSet::new(),
                cards: BTreeSet::new(),
            };
            for line in text.lines() {
                if let Some(id) = line.strip_prefix("game ") {
                    m.games.insert(
                        id.parse()
                            .with_context(|| format!("{}: {line}", path.display()))?,
                    );
                } else if let Some(card) = line.strip_prefix("card ") {
                    m.cards.insert(card.to_string());
                }
            }
            out.push(m);
        }
        Ok(out)
    }

    /// `milestone [--games N]`: choose N of the replayed games greedily
    /// by shared cards, the game needing the fewest cards not yet in the
    /// pool each time, and write them with their pool to
    /// `milestones/replay-<N>.txt`. A game that stops at the setup is left
    /// out: those are the log's shape (one player named, a game begun
    /// late), which no work on the engine changes.
    ///
    /// With `--commander` it chooses among the Commander rooms' games, all
    /// of them unless `--games` says fewer, and writes
    /// `milestones/commander-<N>.txt`.
    fn milestone(args: &[String]) -> Result<()> {
        let mut bulk = corpus::cache("oracle-cards.jsonl");
        let mut want = None;
        let mut rooms = Rooms::TwoPlayer;
        let mut it = args.iter();
        while let Some(a) = it.next() {
            match a.as_str() {
                "--bulk" => bulk = it.next().context("--bulk needs a path")?.clone(),
                "--games" => want = Some(it.next().context("--games needs a number")?.parse()?),
                "--commander" => rooms = Rooms::Commander,
                other => bail!("unknown argument {other}\n{USAGE}"),
            }
        }
        let want = match (want, rooms) {
            (Some(n), _) => n,
            (None, Rooms::TwoPlayer) => 500,
            (None, Rooms::Commander) => usize::MAX,
        };
        let mut names = Names::load(&bulk)?;
        let (texts, modern) = cards_and_lands(&bulk)?;
        let mut candidates: Vec<(u64, BTreeSet<String>)> = Vec::new();
        let mut setup = 0;
        let mut turnless = 0;
        each_replayed(
            Source::Mtgo(rooms),
            &mut names,
            &texts,
            &modern,
            None,
            r::BACKTRACKS,
            &mut turnless,
            |_, g, replayed, names| {
                if matches!(replayed.end.stop(), Some(r::Stop::Setup(_))) {
                    setup += 1;
                } else {
                    candidates.push((g.id, game_cards(g, names)));
                }
            },
        )?;
        candidates.sort_by_key(|c| c.0);
        candidates.dedup_by_key(|c| c.0);
        let mut pool: BTreeSet<String> = BTreeSet::new();
        let mut chosen: Vec<u64> = Vec::new();
        while chosen.len() < want && !candidates.is_empty() {
            // Fewest new cards, then the lowest id, so the choice is the
            // same on every run over the same cache.
            let (k, _) = candidates
                .iter()
                .enumerate()
                .min_by_key(|(_, (id, cards))| (cards.difference(&pool).count(), *id))
                .expect("not empty");
            let (id, cards) = candidates.swap_remove(k);
            pool.extend(cards);
            chosen.push(id);
        }
        chosen.sort();
        let dir = milestones_dir();
        fs::create_dir_all(&dir)?;
        let (path, mut out) = match rooms {
            Rooms::TwoPlayer => (
                dir.join(format!("replay-{want}.txt")),
                format!(
                    "# Chancellor's replay milestone (README, \"The milestone\"): {} games and the {} cards\n\
                     # they use, chosen greedily from the cached games the replay plays, each time the game\n\
                     # needing the fewest cards not yet in the pool. Written by\n\
                     # `chancellor-logs milestone --games {want}`; only Magic Online's game ids, nothing of the logs.\n",
                    chosen.len(),
                    pool.len()
                ),
            ),
            Rooms::Commander => (
                dir.join(format!("commander-{}.txt", chosen.len())),
                format!(
                    "# Chancellor's Commander milestone (README, \"The milestone\"): {} games and the {} cards\n\
                     # they use, every cached game of PDBot's Commander rooms the replay plays past the setup.\n\
                     # Written by `chancellor-logs milestone --commander`; `replay --commander` reports it.\n\
                     # Only Magic Online's game ids, nothing of the logs.\n",
                    chosen.len(),
                    pool.len()
                ),
            ),
        };
        for id in &chosen {
            out.push_str(&format!("game {id}\n"));
        }
        for card in &pool {
            out.push_str(&format!("card {card}\n"));
        }
        fs::write(&path, out)?;
        println!(
            "{} games, {} cards, written to {} ({setup} games stopping at the setup left out)",
            chosen.len(),
            pool.len(),
            path.display()
        );
        Ok(())
    }

    /// `card NAME...`: what the engine makes of each card before any
    /// game, its refusal and the abilities it carries unoffered.
    fn card(args: &[String]) -> Result<()> {
        let texts = card_texts(&corpus::cache("oracle-cards.jsonl"))?;
        for name in args {
            let Some(text) = texts.get(name) else {
                println!("{name}: not in the bulk file");
                continue;
            };
            let (refused, dormant) = Game::reads(text);
            match refused {
                Some(r) => println!("{name}: refused at {}: {}", r.node, r.why),
                None => println!("{name}: runs"),
            }
            for d in dormant {
                println!("  carried, never offered: {d}");
            }
        }
        Ok(())
    }

    /// `cards LIST [--json F] [--top N]`: `card` over every name of a
    /// milestone list (one per line, `#` lines aside), its totals and the
    /// engine's refusals ranked by how many cards each blocks.
    fn cards(args: &[String]) -> Result<()> {
        let mut bulk = corpus::cache("oracle-cards.jsonl");
        let mut json_to = None;
        let mut top = 15;
        let mut list = None;
        let mut it = args.iter();
        while let Some(a) = it.next() {
            match a.as_str() {
                "--bulk" => bulk = it.next().context("--bulk needs a path")?.clone(),
                "--json" => json_to = Some(it.next().context("--json needs a path")?.clone()),
                "--top" => top = it.next().context("--top needs a number")?.parse()?,
                path if !path.starts_with("--") && list.is_none() => list = Some(path.to_string()),
                other => bail!("unknown argument {other}\n{USAGE}"),
            }
        }
        let list = list.context("cards needs a list")?;
        let text = fs::read_to_string(&list).with_context(|| format!("reading {list}"))?;
        let names: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .collect();
        let texts = card_texts(&bulk)?;
        let run = cards::Run {
            list: std::path::Path::new(&list)
                .file_stem()
                .map_or(list.clone(), |s| s.to_string_lossy().into_owned()),
            cards: names
                .par_iter()
                .map(|&name| cards::CardEnd {
                    card: name.to_string(),
                    status: cards::Status::of(texts.get(name)),
                })
                .collect(),
        };
        print_cards(&run, top);
        if let Some(path) = json_to {
            let json = facet_json::to_string(&cards::Written::of(&run))
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            fs::write(&path, json).with_context(|| format!("writing {path}"))?;
        }
        Ok(())
    }

    fn print_cards(run: &cards::Run, top: usize) {
        let cards::Counts {
            cards: all,
            runs,
            runs_whole,
            refused,
            insight_breaks: insight,
            ..
        } = cards::Counts::of(run);
        let missing: Vec<&str> = run
            .cards
            .iter()
            .filter(|c| c.status == cards::Status::Missing)
            .map(|c| c.card.as_str())
            .collect();
        println!(
            "{}: {all} cards, {runs} run ({}), {runs_whole} of them whole ({}), {refused} refused by the engine, {insight} Insight can't read, {} not in the bulk file",
            run.list,
            pct(runs, all),
            pct(runs_whole, all),
            missing.len()
        );
        let ranked = |worklist: &[(&str, Vec<&str>)]| {
            for (key, cards) in worklist.iter().take(top) {
                let more = cards.len().saturating_sub(3);
                let tail = if more > 0 {
                    format!(" and {more} more")
                } else {
                    String::new()
                };
                println!(
                    "  {:>4}  {key}: {}{tail}",
                    cards.len(),
                    cards[..cards.len().min(3)].join("; ")
                );
            }
        };
        let worklist = cards::worklist(run);
        println!(
            "the worklist, {} reasons, by the cards each blocks:",
            worklist.len()
        );
        ranked(&worklist);
        let carried = cards::carried_worklist(run);
        println!(
            "what keeps {} running cards from running whole, {} kinds carried and never offered, by the cards carrying each:",
            runs - runs_whole,
            carried.len()
        );
        ranked(&carried);
        if insight > 0 {
            println!("Insight's queue: {insight} cards whose stop is a line Insight can't read");
        }
        if !missing.is_empty() {
            println!("not in the bulk file: {}", missing.join("; "));
        }
    }

    /// `gate-cards BASELINE.json AFTER.json [--allow F]`: fails on every
    /// card of the list that a change made worse (`cards::check`) and no
    /// line of the allow file names.
    fn gate_cards(args: &[String]) -> Result<()> {
        let mut allow = None;
        let mut runs = Vec::new();
        let mut it = args.iter();
        while let Some(a) = it.next() {
            match a.as_str() {
                "--allow" => allow = Some(it.next().context("--allow needs a path")?.clone()),
                path if !path.starts_with("--") => runs.push(path.to_string()),
                other => bail!("unknown argument {other}\n{USAGE}"),
            }
        }
        let [baseline, after] = runs.as_slice() else {
            bail!("gate-cards needs a baseline and an after run\n{USAGE}");
        };
        // A batch that has allowed nothing has no allow file yet, and its
        // gate is the same command as one that has.
        let allowed = match allow.filter(|path| std::path::Path::new(path).exists()) {
            Some(path) => {
                let text = fs::read_to_string(&path).with_context(|| format!("reading {path}"))?;
                cards::Allowed::parse(&text).map_err(|e| anyhow::anyhow!("{path}: {e}"))?
            }
            None => cards::Allowed::default(),
        };
        let read = |path: &str| -> Result<cards::Run> {
            let text = fs::read_to_string(path).with_context(|| format!("reading {path}"))?;
            facet_json::from_str(&text).map_err(|e| anyhow::anyhow!("{path}: {e}"))
        };
        let (baseline, after) = (read(baseline)?, read(after)?);
        if baseline.list != after.list {
            bail!(
                "the baseline is a run of {} and the after run of {}",
                baseline.list,
                after.list
            );
        }
        print_cards(&after, 0);
        let verdict = cards::check(&baseline, &after, &allowed);
        for (breach, why) in &verdict.allowed {
            println!("allowed: {breach}\n    because {why}");
        }
        for unused in &verdict.unused {
            println!("an allowance no card needed: {unused}");
        }
        for breach in &verdict.breaches {
            println!("FAIL {breach}");
        }
        if !verdict.breaches.is_empty() {
            bail!(
                "the card gate failed: {} cards worse than the baseline",
                verdict.breaches.len()
            );
        }
        println!(
            "the card gate passes, {} cards gained: {}",
            verdict.gained.len(),
            verdict.gained.join("; ")
        );
        Ok(())
    }

    fn replay(args: &[String]) -> Result<()> {
        let mut bulk = corpus::cache("oracle-cards.jsonl");
        let mut top = 12;
        let mut only: Option<u64> = None;
        // Where to write the ids of the games replayed to the end, so two
        // runs can be diffed for a finished game a change broke.
        let mut finished_to: Option<String> = None;
        // Where to write each game's lines followed and its stop, so two
        // runs can be diffed for a game a change made follow fewer.
        let mut lines_to: Option<String> = None;
        // Where to write each milestone game's end, for `gate`.
        let mut json_to: Option<String> = None;
        let mut source = Source::Mtgo(Rooms::TwoPlayer);
        let mut it = args.iter();
        while let Some(a) = it.next() {
            match a.as_str() {
                "--bulk" => bulk = it.next().context("--bulk needs a path")?.clone(),
                "--top" => top = it.next().context("--top needs a number")?.parse()?,
                "--game" => only = Some(it.next().context("--game needs an id")?.parse()?),
                "--finished" => {
                    finished_to = Some(it.next().context("--finished needs a path")?.clone())
                }
                "--lines" => lines_to = Some(it.next().context("--lines needs a path")?.clone()),
                "--json" => json_to = Some(it.next().context("--json needs a path")?.clone()),
                "--arena" => source = Source::Arena,
                "--commander" => source = Source::Mtgo(Rooms::Commander),
                other => bail!("unknown argument {other}\n{USAGE}"),
            }
        }
        let mut names = Names::load(&bulk)?;
        let (texts, modern) = cards_and_lands(&bulk)?;
        let milestones = read_milestones()?;
        let mut ends: Vec<ratchet::MilestoneGames> = milestones
            .iter()
            .map(|ms| ratchet::MilestoneGames {
                name: ms.name.clone(),
                games: Vec::new(),
            })
            .collect();
        let mut per_game: Vec<(u64, usize, String, usize, String)> = Vec::new();

        let mut eligible = 0;
        let mut turnless = 0;
        let mut finished = 0;
        let mut finished_ids = Vec::new();
        let mut winner_line = 0;
        // Games whose replay relied on a land the log never names, and
        // those of them to the end.
        let mut unseen = (0, 0);
        let mut checks = Checks::default();
        // Lines before each game's stop (all of a finished game's), and all
        // lines: a smoother measure than games to the end, which moves only
        // when a game's last stop goes.
        let mut followed = 0;
        let mut lines = 0;
        // Reason (or card) -> games, and the first game and line it stopped.
        let mut reasons: HashMap<String, (usize, String)> = HashMap::new();
        let mut by_card: HashMap<String, usize> = HashMap::new();
        let mut reached: std::collections::BTreeMap<u32, (usize, usize)> = Default::default();
        // Per milestone: games seen, finished, lines followed, lines, and
        // its stops by card and node.
        let mut within: Vec<MilestoneRun> = milestones.iter().map(|_| Default::default()).collect();
        // What the engine makes of each card, before any game.
        let mut reads: HashMap<String, Option<String>> = HashMap::new();
        let only_set: Option<BTreeSet<u64>> = only.map(|o| BTreeSet::from([o]));
        let games = each_replayed(
            source,
            &mut names,
            &texts,
            &modern,
            only_set.as_ref(),
            r::BACKTRACKS,
            &mut turnless,
            |m, g, replayed, names| {
                eligible += 1;
                if only.is_some() {
                    print_game(m, g, replayed);
                }
                if !replayed.unseen.is_empty() {
                    unseen.0 += 1;
                    unseen.1 += (replayed.end == End::Finished) as usize;
                }
                let stop_at = replayed.end.entry();
                let turn = turn_at(g, stop_at.unwrap_or(g.entries.len()));
                let these = stop_at.unwrap_or(g.entries.len());
                per_game.push((
                    g.id,
                    these,
                    replayed.unseen.join(","),
                    g.entries.len(),
                    match replayed.end.stop() {
                        None => "finished".into(),
                        Some(stop) => format!(
                            "{stop}\t{}",
                            g.entries
                                .get(these)
                                .map_or(String::new(), |e| anonymise(&e.text, &m.players))
                        ),
                    },
                ));
                lines += g.entries.len();
                followed += these;
                let checked = Checks::of(g, replayed);
                checks.add(checked);
                let example = |at: usize| {
                    let line = g
                        .entries
                        .get(at)
                        .map_or(String::new(), |e| anonymise(&e.text, &m.players));
                    format!("game {} line: {line}", g.id)
                };
                for ((ms, run), ends) in milestones.iter().zip(&mut within).zip(&mut ends) {
                    if !ms.games.contains(&g.id) {
                        continue;
                    }
                    ends.games.push(GameEnd::of(g, replayed));
                    run.seen += 1;
                    let refused: Vec<String> = game_cards(g, names)
                        .into_iter()
                        .filter_map(|c| {
                            let r = reads.entry(c.clone()).or_insert_with(|| {
                                texts.get(&c).and_then(|t| Game::reads(t).0).map(|u| u.node)
                            });
                            r.as_ref().map(|node| format!("{c}: {node}"))
                        })
                        .collect();
                    *run.refusing.entry(refused.len()).or_default() += 1;
                    for c in &refused {
                        let e = run.refused.entry(c.clone()).or_default();
                        e.0 += 1;
                        e.1 += (refused.len() == 1) as usize;
                    }
                    run.lines += g.entries.len();
                    run.followed += these;
                    run.checks.add(checked);
                    run.whole.0 += g.unrecognised().next().is_none() as usize;
                    run.whole.1 += names.whole(g) as usize;
                    if !replayed.unseen.is_empty() {
                        run.unseen.0 += 1;
                        run.unseen.1 += (replayed.end == End::Finished) as usize;
                    }
                    if replayed.presumed > 0 {
                        run.presumed.0 += 1;
                        run.presumed.1 += (replayed.end == End::Finished) as usize;
                    }
                    if let End::Masked { stop, diverged, .. } = &replayed.end {
                        run.masked.push(format!(
                            "{stop}\n        {}\n        every way past it diverged: {:?}\n        {}",
                            example(stop_at.expect("stopped")),
                            diverged.divergence,
                            example(diverged.entry)
                        ));
                    }
                    match (replayed.end.stop(), stop_at) {
                        (Some(stop), Some(at)) => {
                            let key = match stop.card() {
                                Some(c) => format!("{c}: {}", stop.kind()),
                                None => stop.kind(),
                            };
                            if refused.is_empty() {
                                run.clean
                                    .push(format!("{key}\n        e.g. {}", example(at)));
                            }
                            if matches!(stop, r::Stop::Diverged(_)) {
                                run.diverged
                                    .push(format!("{stop}\n        {}", example(at)));
                            }
                            if matches!(stop, r::Stop::GaveUp(_)) {
                                run.gave_up.push(format!("{stop}\n        {}", example(at)));
                            }
                            let s = run.stops.entry(key).or_insert_with(|| (0, example(at)));
                            s.0 += 1;
                        }
                        _ => run.finished += 1,
                    }
                }
                let row = reached.entry(turn).or_default();
                match (replayed.end.stop(), stop_at) {
                    (Some(stop), Some(at)) => {
                        row.1 += 1;
                        let r = reasons
                            .entry(stop.kind())
                            .or_insert_with(|| (0, example(at)));
                        r.0 += 1;
                        if let Some(c) = stop.card() {
                            *by_card.entry(format!("{}: {c}", stop.kind())).or_default() += 1;
                        }
                    }
                    _ => {
                        row.0 += 1;
                        finished += 1;
                        finished_ids.push(g.id);
                        winner_line += g.winner.is_some() as usize;
                    }
                }
            },
        )?;
        if only.is_some() {
            return Ok(());
        }
        if let Some(path) = finished_to {
            finished_ids.sort();
            let ids: String = finished_ids.iter().map(|id| format!("{id}\n")).collect();
            std::fs::write(&path, ids).with_context(|| format!("writing {path}"))?;
        }
        if let Some(path) = lines_to {
            per_game.sort();
            let rows: String = per_game
                .iter()
                .map(|(id, these, unseen, all, stop)| {
                    format!(
                        "{id}\t{these}\t{all}\t{}\t{unseen}\n",
                        stop.replace('\n', " ")
                    )
                })
                .collect();
            std::fs::write(&path, rows).with_context(|| format!("writing {path}"))?;
        }
        if let Some(path) = json_to {
            for ms in &mut ends {
                ms.games.sort_by_key(|g| g.game);
            }
            let json = facet_json::to_string(&ratchet::Run { milestones: ends })
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            std::fs::write(&path, json).with_context(|| format!("writing {path}"))?;
        }
        let which = match source {
            Source::Mtgo(Rooms::TwoPlayer) => {
                "those that parse into events whole, whose every card Insight reads whole,"
            }
            Source::Mtgo(Rooms::Commander) => {
                "each to its first line unread or card refused, whatever else it holds,"
            }
            Source::Arena => "those that parse into events whole, whatever Insight reads of them,",
        };
        println!(
            "{eligible} of {games} games replayed: {which} and that reach a first turn ({turnless} more don't: empty logs and concessions during the mulligans)"
        );
        println!(
            "replayed to the end: {finished} ({}), {winner_line} of them to the log's winner line",
            pct(finished, eligible)
        );
        println!(
            "lines followed: {followed} of {lines} ({:.2}%), the lines before each game's stop",
            100.0 * followed as f64 / lines.max(1) as f64
        );
        println!(
            "relied on a land the log never names, found as a hypothesis: {} games, {} of them to the end",
            unseen.0, unseen.1
        );
        if checks.agreed + checks.diverged + checks.unreached > 0 {
            println!("{}", checks.line());
        }
        // A milestone of the other rooms' games is the other run's to
        // report.
        for (ms, run) in milestones
            .iter()
            .zip(&within)
            .filter(|(_, run)| run.seen > 0)
        {
            println!(
                "\nmilestone {}: {} games, {} cards; {} of the games replayed here",
                ms.name,
                ms.games.len(),
                ms.cards.len(),
                run.seen
            );
            println!(
                "  parse into events whole: {}; and Insight reads every card: {}",
                run.whole.0, run.whole.1
            );
            println!(
                "  replayed to the end: {} ({})",
                run.finished,
                pct(run.finished, ms.games.len())
            );
            println!(
                "  lines followed: {} of {} ({:.2}%)",
                run.followed,
                run.lines,
                100.0 * run.followed as f64 / run.lines.max(1) as f64
            );
            println!(
                "  relied on a land the log never names: {} games, {} of them to the end",
                run.unseen.0, run.unseen.1
            );
            println!(
                "  relied on a card no one named in a graveyard having no ability there: {} games, {} of them to the end",
                run.presumed.0, run.presumed.1
            );
            let c = run.checks;
            if c.agreed + c.diverged + c.unreached > 0 {
                println!("  {}", c.line());
            }
            let mut stops: Vec<_> = run.stops.iter().collect();
            stops.sort_by(|a, b| b.1 .0.cmp(&a.1 .0).then(a.0.cmp(b.0)));
            println!("  worklist: its stops by games, the card and the node");
            for (key, (n, example)) in stops.iter().take(top) {
                println!("{n:>6}  {key}\n        e.g. {example}");
            }
            let refusing: Vec<String> = run
                .refusing
                .iter()
                .map(|(k, n)| format!("{k}: {n}"))
                .collect();
            println!(
                "  games by how many of their cards the engine refuses before any game: {}",
                refusing.join(", ")
            );
            println!(
                "  divergences, the engine disagreeing with the log ({}):",
                run.diverged.len()
            );
            for d in &run.diverged {
                println!("        {d}");
            }
            println!(
                "  gave up going back, maybe divergences, maybe a search too big ({}):",
                run.gave_up.len()
            );
            for d in &run.gave_up {
                println!("        {d}");
            }
            println!(
                "  divergences masked by a refusal, a refusal on one way stopping the game where every way past it diverged ({}):",
                run.masked.len()
            );
            for d in &run.masked {
                println!("        {d}");
            }
            println!("  stops of games with no card refused:");
            for c in &run.clean {
                println!("        {c}");
            }
            let mut refused: Vec<_> = run.refused.iter().collect();
            refused.sort_by(|a, b| {
                b.1 .1
                    .cmp(&a.1 .1)
                    .then(b.1 .0.cmp(&a.1 .0))
                    .then(a.0.cmp(b.0))
            });
            println!("  refused cards: games it alone is refused in, games it is in");
            for (card, (n, alone)) in refused.iter().take(top) {
                println!("{alone:>6} {n:>4}  {card}");
            }
        }
        let mut reasons: Vec<_> = reasons.into_iter().collect();
        reasons.sort_by(|a, b| b.1 .0.cmp(&a.1 .0).then(a.0.cmp(&b.0)));
        println!("\nstop reasons by games:");
        for (kind, (n, example)) in reasons.iter().take(top) {
            println!("{n:>6}  {kind}\n        e.g. {example}");
        }
        let mut cards: Vec<_> = by_card.into_iter().collect();
        cards.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        println!("\nstops by card:");
        for (card, n) in cards.iter().take(top) {
            println!("{n:>6}  {card}");
        }
        println!(
            "\nturn reached (each player's own count, as the log numbers turns; 0 is the setup):"
        );
        println!("  turn  finished  stopped");
        for (turn, (f, s)) in &reached {
            println!("  {turn:>4}  {f:>8}  {s:>7}");
        }
        Ok(())
    }

    /// How many times `BACKTRACKS` the gate reruns a game that newly gives
    /// up with, to tell the search from the engine.
    const RERUN: usize = 64;

    /// `gate BASELINE AFTER [--allow F]...`: two runs' `replay --json`, and
    /// every milestone game a change broke (`ratchet::check`), failing if
    /// any. A game that newly gives up is replayed again going back `RERUN`
    /// times as often, and passes if it then gets past its line without
    /// diverging: its stop was the search, not the engine.
    fn gate(args: &[String]) -> Result<()> {
        let mut bulk = corpus::cache("oracle-cards.jsonl");
        // Repeatable: batch 26 passed two and silently kept only the last.
        let mut allow: Vec<String> = Vec::new();
        let mut runs = Vec::new();
        let mut it = args.iter();
        while let Some(a) = it.next() {
            match a.as_str() {
                "--bulk" => bulk = it.next().context("--bulk needs a path")?.clone(),
                "--allow" => allow.push(it.next().context("--allow needs a path")?.clone()),
                path if !path.starts_with("--") => runs.push(path.to_string()),
                other => bail!("unknown argument {other}\n{USAGE}"),
            }
        }
        let [baseline, after] = runs.as_slice() else {
            bail!("gate needs a baseline and an after run\n{USAGE}");
        };
        let read = |path: &str| -> Result<ratchet::Run> {
            let text = fs::read_to_string(path).with_context(|| format!("reading {path}"))?;
            facet_json::from_str(&text).map_err(|e| anyhow::anyhow!("{path}: {e}"))
        };
        let (baseline, after) = (read(baseline)?, read(after)?);
        // A batch that has allowed nothing has no allow file yet, and its
        // gate is the same command as one that has.
        let mut allow_text = String::new();
        for path in allow
            .iter()
            .filter(|path| std::path::Path::new(path).exists())
        {
            let text = fs::read_to_string(path).with_context(|| format!("reading {path}"))?;
            Allowed::parse(&text).map_err(|e| anyhow::anyhow!("{path}: {e}"))?;
            allow_text.push_str(&text);
            allow_text.push('\n');
        }
        let allowed = Allowed::parse(&allow_text)
            .map_err(|e| anyhow::anyhow!("--allow files together: {e}"))?;
        for ms in &after.milestones {
            let count = |f: &dyn Fn(&GameEnd) -> bool| ms.games.iter().filter(|g| f(g)).count();
            let stopped = |kind| move |g: &GameEnd| matches!(&g.end, Ended::Stopped { stop, .. } if *stop == kind);
            println!(
                "{}: {} games, {} to the end, {} lines followed, {} divergences, {} masked by a refusal, {} gave up going back, {} presuming a card in a graveyard",
                ms.name,
                ms.games.len(),
                count(&|g| g.end == Ended::Finished),
                ms.games.iter().map(GameEnd::followed).sum::<usize>(),
                count(&stopped(ratchet::StopKind::Diverged)),
                count(&|g| matches!(g.end, Ended::Masked { .. })),
                count(&stopped(ratchet::StopKind::GaveUp)),
                count(&|g| g.presumed > 0),
            );
        }
        let verdict = ratchet::check(&baseline, &after, &allowed);
        for (breach, why) in &verdict.allowed {
            println!("allowed: {breach}\n    because {why}");
        }
        for unused in &verdict.unused {
            println!("an allowance no game needed: {unused}");
        }
        let (gave_up, mut breaches): (Vec<Breach>, Vec<Breach>) = verdict
            .breaches
            .into_iter()
            .partition(|b| matches!(b, Breach::GivesUp { .. }));
        if !gave_up.is_empty() {
            let games: BTreeSet<u64> = gave_up.iter().map(Breach::game).collect();
            let mut names = Names::load(&bulk)?;
            let (texts, modern) = cards_and_lands(&bulk)?;
            let mut rerun: HashMap<u64, End> = HashMap::new();
            let mut turnless = 0;
            // A milestone's games may be either rooms'.
            for rooms in [Rooms::TwoPlayer, Rooms::Commander] {
                each_replayed(
                    Source::Mtgo(rooms),
                    &mut names,
                    &texts,
                    &modern,
                    Some(&games),
                    r::BACKTRACKS * RERUN,
                    &mut turnless,
                    |_, g, replayed, _| {
                        rerun.insert(g.id, replayed.end.clone());
                    },
                )?;
            }
            // The games the deeper search took past their stop, and as far
            // as it took them: to the end, past every line.
            let mut searched: HashMap<u64, usize> = HashMap::new();
            for breach in gave_up {
                let Breach::GivesUp { game, at, .. } = &breach else {
                    unreachable!("partitioned")
                };
                let end = rerun.get(game);
                let past = end.is_some_and(|e| {
                    e.entry().is_none_or(|entry| entry > *at)
                        && !matches!(e, End::Masked { .. })
                        && !matches!(e.stop(), Some(r::Stop::Diverged(_)))
                });
                let said = end.map_or("not replayed".to_string(), |e| format!("{}", Ended::of(e)));
                if past {
                    println!(
                        "the search: {breach}\n    going back {} times, now {said}",
                        r::BACKTRACKS * RERUN
                    );
                    let followed = end.and_then(End::entry).unwrap_or(usize::MAX);
                    searched.insert(*game, followed);
                } else {
                    println!(
                        "not shown the search: {breach}\n    going back {} times, still {said}",
                        r::BACKTRACKS * RERUN
                    );
                    breaches.push(breach);
                }
            }
            // The lines a game lost by giving up are the search's too
            // when going back further follows as many as it did before.
            breaches.retain(|b| match b {
                Breach::Fewer {
                    game,
                    followed: (before, _),
                    ..
                } if searched.get(game).is_some_and(|f| f >= before) => {
                    println!("the search: {b}");
                    false
                }
                _ => true,
            });
        }
        breaches.sort_by_key(Breach::game);
        for breach in &breaches {
            println!("FAIL {breach}");
        }
        if !breaches.is_empty() {
            let games: BTreeSet<u64> = breaches.iter().map(Breach::game).collect();
            bail!(
                "the gate failed: {} breaches in {} milestone games",
                breaches.len(),
                games.len()
            );
        }
        println!("the gate passes");
        Ok(())
    }

    #[derive(Default)]
    struct MilestoneRun {
        seen: usize,
        /// Games relying on a land the log never names, and those of them
        /// to the end.
        unseen: (usize, usize),
        /// Games relying on a card no one named in a graveyard having no
        /// ability that works there, and those of them to the end.
        presumed: (usize, usize),
        finished: usize,
        followed: usize,
        lines: usize,
        stops: HashMap<String, (usize, String)>,
        /// The stops of games none of whose cards the engine refuses.
        clean: Vec<String>,
        /// Every divergence, with its game and line.
        diverged: Vec<String>,
        /// Every stop where the replay ran out of tries going back.
        gave_up: Vec<String>,
        /// Every refusal reported in front of a divergence
        /// (`End::Masked`), with it.
        masked: Vec<String>,
        /// Games by how many of their cards the engine refuses.
        refusing: std::collections::BTreeMap<usize, usize>,
        /// Each refused card: the games it is in, and those it is the
        /// only refused card of.
        refused: HashMap<String, (usize, usize)>,
        checks: Checks,
        /// Games that parse into events whole, and those whose every card
        /// Insight reads whole too.
        whole: (usize, usize),
    }

    /// A game's commander-damage lines (CR 903.10a), each a check of the
    /// engine's count: followed, so agreeing; the one its replay diverged
    /// at; and those after its stop, not reached.
    #[derive(Default, Clone, Copy)]
    struct Checks {
        agreed: usize,
        diverged: usize,
        unreached: usize,
    }

    impl Checks {
        fn of(g: &log::Game, replayed: &r::Replay) -> Checks {
            let stop = replayed.end.entry().unwrap_or(g.entries.len());
            let diverged = matches!(
                replayed.end.stop(),
                Some(r::Stop::Diverged(r::Divergence::Disagrees {
                    what: r::Checked::CommanderDamage,
                    ..
                }))
            );
            let mut c = Checks::default();
            for (k, e) in g.entries.iter().enumerate() {
                if !matches!(
                    e.event,
                    log::Event::CommanderDamage { .. } | log::Event::LosesToCommanderDamage { .. }
                ) {
                    continue;
                }
                match k.cmp(&stop) {
                    std::cmp::Ordering::Less => c.agreed += 1,
                    std::cmp::Ordering::Equal if diverged => c.diverged += 1,
                    _ => c.unreached += 1,
                }
            }
            c
        }

        fn add(&mut self, o: Checks) {
            self.agreed += o.agreed;
            self.diverged += o.diverged;
            self.unreached += o.unreached;
        }

        fn line(&self) -> String {
            format!(
                "commander damage lines (CR 903.10a): {} reached, {} agreeing with the engine and {} diverging; {} after their game's stop",
                self.agreed + self.diverged,
                self.agreed,
                self.diverged,
                self.unreached
            )
        }
    }

    /// One game's replay, line by line, with what the engine did.
    fn print_game(m: &log::Match, g: &log::Game, replayed: &r::Replay) {
        println!("game {} (game {} of the match)", g.id, g.number);
        let last = replayed.end.entry().unwrap_or(g.entries.len());
        for t in replayed
            .trace
            .iter()
            .filter(|t| t.entry == 0 && t.did.starts_with("set up"))
        {
            println!("  {}", anonymise(&t.did, &m.players));
        }
        for (i, e) in g.entries.iter().enumerate().take(last + 1) {
            println!("{i:>4} {}", anonymise(&e.text, &m.players));
            for t in replayed
                .trace
                .iter()
                .filter(|t| t.entry == i && !t.did.starts_with("set up"))
            {
                println!("       -> {}", t.did);
            }
        }
        if let Some(game) = &replayed.game {
            let life: Vec<String> = game
                .players()
                .iter()
                .enumerate()
                .map(|(k, p)| format!("P{} {}", k + 1, p.life()))
                .collect();
            println!("  life as it ended: {}", life.join(", "));
        }
        match &replayed.end {
            End::Finished => println!("replayed to the end"),
            End::Stopped { entry, stop } => println!("stopped at line {entry}: {stop}"),
            End::Masked {
                entry,
                stop,
                diverged,
            } => println!(
                "stopped at line {entry}: {stop}\nevery way past it diverged at line {}: {:?}",
                diverged.entry, diverged.divergence
            ),
        }
    }

    fn coverage(args: &[String]) -> Result<()> {
        let mut bulk = corpus::cache("oracle-cards.jsonl");
        let mut top = 25;
        let mut source = Source::Mtgo(Rooms::TwoPlayer);
        let mut it = args.iter();
        while let Some(a) = it.next() {
            match a.as_str() {
                "--bulk" => bulk = it.next().context("--bulk needs a path")?.clone(),
                "--top" => top = it.next().context("--top needs a number")?.parse()?,
                "--arena" => source = Source::Arena,
                "--commander" => source = Source::Mtgo(Rooms::Commander),
                other => bail!("unknown argument {other}\n{USAGE}"),
            }
        }
        let (all, malformed) = load_matches(source)?;

        let mut names = Names::load(&bulk)?;
        let mut read_card = |name: &str| names.read(name);

        let mut matches = 0;
        let mut games = 0;
        let mut parsed_whole = 0;
        let mut insight_whole = 0;
        let mut both_whole = 0;
        let mut by_format: HashMap<String, (usize, usize)> = HashMap::new();
        let mut modern_tagged = (0, 0);
        let mut kinds: HashMap<String, (usize, String)> = HashMap::new();
        let mut blocks: HashMap<String, (usize, Read)> = HashMap::new();
        for m in &all {
            matches += 1;
            // A freeform match names its real format, if at all, in the
            // comment or the Gatherling event.
            let modern = m.format == "Freeform"
                && std::iter::once(&m.comment)
                    .chain(m.games.iter().flat_map(|g| &g.notes))
                    .any(|t| t.to_lowercase().contains("modern"));
            for g in &m.games {
                games += 1;
                let f = by_format.entry(m.format.clone()).or_default();
                f.0 += 1;
                if m.format == "Freeform" {
                    modern_tagged.1 += 1;
                    modern_tagged.0 += modern as usize;
                }
                let mut whole = true;
                for line in g.unrecognised() {
                    whole = false;
                    let k = kinds
                        .entry(shape(line, &m.players))
                        .or_insert_with(|| (0, anonymise(line, &m.players)));
                    k.0 += 1;
                }
                parsed_whole += whole as usize;
                let names: BTreeSet<&str> = g
                    .entries
                    .iter()
                    .flat_map(|e| e.event.cards())
                    .filter(|c| !c.is_token())
                    .map(|c| c.name())
                    .collect();
                let unread: BTreeSet<(String, Read)> = names
                    .into_iter()
                    .map(&mut read_card)
                    .filter(|(_, r)| *r != Read::Whole)
                    .collect();
                if unread.is_empty() {
                    insight_whole += 1;
                    f.1 += 1;
                    both_whole += whole as usize;
                }
                for (n, r) in unread {
                    blocks.entry(n).or_insert((0, r)).0 += 1;
                }
            }
        }

        println!("{matches} matches ({malformed} unreadable), {games} games");
        println!(
            "parsed into events whole: {parsed_whole}/{games} games ({})",
            pct(parsed_whole, games)
        );
        println!(
            "every card read whole by Insight: {insight_whole}/{games} games ({}); both: {both_whole} ({})",
            pct(insight_whole, games),
            pct(both_whole, games)
        );
        let mut formats: Vec<_> = by_format.into_iter().collect();
        formats.sort();
        for (f, (n, ok)) in formats {
            println!(
                "  {f:<16} {n:>6} games, Insight reads {ok} whole ({})",
                pct(ok, n)
            );
        }
        println!(
            "  Freeform games whose comment or event says Modern: {}/{}",
            modern_tagged.0, modern_tagged.1
        );

        let mut kinds: Vec<_> = kinds.into_iter().collect();
        kinds.sort_by(|a, b| b.1 .0.cmp(&a.1 .0).then(a.0.cmp(&b.0)));
        println!(
            "\nunrecognised line kinds: {} kinds, {} lines",
            kinds.len(),
            kinds.iter().map(|k| k.1 .0).sum::<usize>()
        );
        for (shape, (n, example)) in kinds.iter().take(top) {
            println!("{n:>6}  {shape}\n        e.g. {example}");
        }

        let mut worklist: Vec<_> = blocks.into_iter().collect();
        worklist.sort_by(|a, b| b.1 .0.cmp(&a.1 .0).then(a.0.cmp(&b.0)));
        println!("\nworklist: cards by games they keep Insight from reading whole");
        for (name, (n, r)) in worklist.iter().take(top) {
            let why = match r {
                Read::Missing => "  (not in the bulk file)",
                _ => "",
            };
            println!("{n:>6}  {name}{why}");
        }
        let missing: Vec<_> = worklist
            .iter()
            .filter(|(_, (_, r))| *r == Read::Missing)
            .map(|(name, (n, _))| format!("{name} ({n})"))
            .collect();
        println!(
            "\nnames not in the bulk file ({}): {}",
            missing.len(),
            missing.join(", ")
        );
        Ok(())
    }

    /// Where `arena pull` keeps Arena's matches, one `<match id>.jsonl`
    /// each under `matches/`, and the card names, beside PDBot's logs and
    /// as far from git: the logs carry players' names and account ids.
    fn arena_dir() -> PathBuf {
        cache_dir().with_file_name("arena")
    }

    /// Arena's log folder on a Linux machine running it under Steam's
    /// Proton (app 2141910), from the home directory.
    const ARENA_LOGS: &str = ".local/share/Steam/steamapps/compatdata/2141910/pfx/drive_c/users/steamuser/AppData/LocalLow/Wizards Of The Coast/MTGA";
    /// Where the client keeps its card database, `Raw_CardDatabase_<hash>.mtga`.
    const ARENA_RAW: &str = ".local/share/Steam/steamapps/common/MTGA/MTGA_Data/Downloads/Raw";
    /// Arena keeps two sessions' logs and overwrites the older as it starts:
    /// the previous first, so a match both hold keeps its order.
    const ARENA_LOG_FILES: [&str; 2] = ["Player-prev.log", "Player.log"];

    /// A path quoted for the remote shell `ssh` hands it to.
    fn sh_quote(s: &str) -> String {
        format!("'{}'", s.replace('\'', r"'\''"))
    }

    /// A file on `host` by its path from the home directory, read with
    /// `cat` over ssh: nothing there is written.
    fn remote_read(host: &str, path: &str) -> Result<Vec<u8>> {
        let out = std::process::Command::new("ssh")
            .arg(host)
            .arg(format!("cat -- \"$HOME\"/{}", sh_quote(path)))
            .output()
            .with_context(|| format!("running ssh {host}"))?;
        if !out.status.success() {
            bail!(
                "ssh {host} cat {path}: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        Ok(out.stdout)
    }

    fn remote_ls(host: &str, dir: &str) -> Result<Vec<String>> {
        let out = std::process::Command::new("ssh")
            .arg(host)
            .arg(format!("ls -1 -- \"$HOME\"/{}", sh_quote(dir)))
            .output()
            .with_context(|| format!("running ssh {host}"))?;
        if !out.status.success() {
            bail!(
                "ssh {host} ls {dir}: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        Ok(String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::to_string)
            .collect())
    }

    /// Write `bytes` to `path` whole or not at all.
    fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> Result<()> {
        let part = path.with_extension("part");
        fs::write(&part, bytes).with_context(|| format!("writing {}", part.display()))?;
        fs::rename(&part, path).with_context(|| format!("renaming to {}", path.display()))?;
        Ok(())
    }

    /// `arena pull [--host H]`: copy Arena's two logs from `H` (saturn by
    /// default) and keep each match they hold in the cache, merged with
    /// what an earlier pull kept of it, so the cache accumulates the
    /// matches Arena's logs forget. The card names come from the client's
    /// own database, read again only when its file (named by its hash)
    /// changes. Safe to rerun: a pull never loses a line a match had.
    fn arena_pull(args: &[String]) -> Result<()> {
        let mut host = "saturn".to_string();
        let mut it = args.iter();
        while let Some(a) = it.next() {
            match a.as_str() {
                "--host" => host = it.next().context("--host needs a name")?.clone(),
                other => bail!("unknown argument {other}\n{USAGE}"),
            }
        }
        let dir = arena_dir();
        let matches_dir = dir.join("matches");
        fs::create_dir_all(&matches_dir)?;

        let db_name = remote_ls(&host, ARENA_RAW)?
            .into_iter()
            .find(|n| n.starts_with("Raw_CardDatabase_") && n.ends_with(".mtga"))
            .context("no Raw_CardDatabase_*.mtga in Arena's Raw folder")?;
        let version = dir.join("cards.version");
        let cards = dir.join("cards.tsv");
        if fs::read_to_string(&version).ok().as_deref() != Some(db_name.as_str()) || !cards.exists()
        {
            let started = Instant::now();
            let bytes = remote_read(&host, &format!("{ARENA_RAW}/{db_name}"))?;
            let tmp = dir.join("card-database.sqlite.part");
            fs::write(&tmp, &bytes)?;
            let db = read_card_database(&tmp);
            fs::remove_file(&tmp)?;
            let db = db?;
            write_atomic(&cards, db.to_tsv().as_bytes())?;
            write_atomic(&version, db_name.as_bytes())?;
            eprintln!(
                "card database {db_name}: {} cards, {:.1} MB in {:.1}s",
                db.len(),
                bytes.len() as f64 / 1e6,
                started.elapsed().as_secs_f64()
            );
        }

        let mut pulled: std::collections::BTreeMap<arena::MatchId, Vec<String>> =
            Default::default();
        for file in ARENA_LOG_FILES {
            let bytes = remote_read(&host, &format!("{ARENA_LOGS}/{file}"))?;
            let text = String::from_utf8_lossy(&bytes);
            let split = arena::split(&text);
            eprintln!(
                "{file}: {:.1} MB, {} matches",
                bytes.len() as f64 / 1e6,
                split.len()
            );
            for (id, lines) in split {
                let have = pulled.entry(id).or_default();
                *have = arena::merge(have, &lines);
            }
        }
        let (mut new, mut grew, mut same) = (0, 0, 0);
        for (id, lines) in &pulled {
            let path = matches_dir.join(format!("{id}.jsonl"));
            let kept: Vec<String> = match fs::read_to_string(&path) {
                Ok(t) => t.lines().map(str::to_string).collect(),
                Err(_) => Vec::new(),
            };
            let merged = arena::merge(&kept, lines);
            if merged.len() == kept.len() {
                same += 1;
                continue;
            }
            if kept.is_empty() {
                new += 1;
            } else {
                grew += 1;
            }
            write_atomic(&path, (merged.join("\n") + "\n").as_bytes())?;
        }
        let total = fs::read_dir(&matches_dir)?
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".jsonl"))
            .count();
        eprintln!(
            "{} matches in the logs: {new} new, {grew} with more lines, {same} unchanged; {total} cached in {}",
            pulled.len(),
            matches_dir.display()
        );
        Ok(())
    }

    /// The names and ability texts of Arena's SQLite card database, in
    /// English. A card's title has up to three forms (`Formatted` 0, 1,
    /// 2); 1 is the one with the name as printed.
    fn read_card_database(path: &std::path::Path) -> Result<arena::CardDb> {
        let conn = rusqlite::Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        let mut db = arena::CardDb::new();
        let mut best: HashMap<u32, (i64, String, bool, bool)> = HashMap::new();
        let mut q = conn.prepare(
            "SELECT c.GrpId, l.Loc, l.Formatted, c.IsToken, c.IsRebalanced FROM Cards c \
             JOIN Localizations_enUS l ON l.LocId = c.TitleId",
        )?;
        let rows = q.query_map([], |r| {
            Ok((
                r.get::<_, u32>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, bool>(3)?,
                r.get::<_, bool>(4)?,
            ))
        })?;
        for row in rows {
            let (grp, name, formatted, token, rebalanced) = row?;
            let rank = if formatted == 1 { 0 } else { 1 + formatted };
            let e = best
                .entry(grp)
                .or_insert((i64::MAX, String::new(), false, false));
            if rank < e.0 {
                *e = (rank, name, token, rebalanced);
            }
        }
        for (grp, (_, name, token, rebalanced)) in best {
            db.add_card(grp, &name, token, rebalanced);
        }
        // `Category` 1 is an activated ability, 2 a triggered one.
        let mut q = conn.prepare(
            "SELECT a.Id, l.Loc, l.Formatted, a.Category FROM Abilities a \
             JOIN Localizations_enUS l ON l.LocId = a.TextId",
        )?;
        let rows = q.query_map([], |r| {
            Ok((
                r.get::<_, u32>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?;
        let mut abilities: HashMap<u32, (i64, String, bool)> = HashMap::new();
        for row in rows {
            let (id, text, formatted, category) = row?;
            let rank = if formatted == 1 { 0 } else { 1 + formatted };
            let e = abilities
                .entry(id)
                .or_insert((i64::MAX, String::new(), false));
            if rank < e.0 {
                *e = (rank, text, category == 1);
            }
        }
        for (id, (_, text, activated)) in abilities {
            db.add_ability(id, &text, activated);
        }
        Ok(db)
    }

    /// `arena show MATCH`: a kept match's games as the log's lines, each
    /// state Arena gave in full, and what Arena says beyond them.
    fn arena_show(args: &[String]) -> Result<()> {
        let arg = args.first().context("arena show needs a match id")?;
        // A fixture, `PREFIX.jsonl` beside its `PREFIX.cards.tsv`.
        let m = if let Some(prefix) = arg.strip_suffix(".jsonl") {
            let lines: Vec<String> = fs::read_to_string(arg)?
                .lines()
                .map(str::to_string)
                .collect();
            let db = arena::CardDb::from_tsv(&fs::read_to_string(format!("{prefix}.cards.tsv"))?);
            let id = arena::MatchId::new("0").expect("an id");
            arena::import(&id, &lines, &db)?
        } else {
            let id = arena::MatchId::new(arg).context("arena show needs a match id")?;
            let (all, _) = arena_matches()?;
            all.into_iter()
                .find(|m| m.id == id)
                .with_context(|| format!("no match {id} kept"))?
        };
        let id = m.id.clone();
        println!(
            "match {id}: {} ({}, {}), {} games, watched by P{}",
            m.event,
            m.format,
            m.variant,
            m.log.games.len(),
            m.watcher.0 + 1
        );
        for (g, detail) in m.log.games.iter().zip(&m.games) {
            println!(
                "\n== game {} ({}): {} states, {} damage events, {} mana payments",
                g.number,
                g.id,
                detail.states,
                detail.damage.len(),
                detail.mana_paid.len()
            );
            for (i, e) in g.entries.iter().enumerate() {
                println!("{i:>4} {}", e.text);
                if let log::Event::State(s) = &e.event {
                    for (k, p) in s.players.iter().enumerate() {
                        println!(
                            "       P{}: hand {:?}; graveyard {:?}; battlefield {:?}",
                            k + 1,
                            p.hand,
                            p.graveyard.iter().map(|c| c.name()).collect::<Vec<_>>(),
                            p.battlefield
                        );
                    }
                }
            }
        }
        Ok(())
    }

    /// `arena fixture MATCH --game N --states K --out PREFIX`: a kept
    /// match cut down to a test fixture (`arena::fixture`): only what an
    /// import reads, players as their seats, and game N's first K states,
    /// written to `PREFIX.jsonl` with the cards it names in
    /// `PREFIX.cards.tsv`.
    fn arena_fixture(args: &[String]) -> Result<()> {
        let mut it = args.iter();
        let id = it
            .next()
            .and_then(|a| arena::MatchId::new(a))
            .context("arena fixture needs a match id")?;
        let (mut game, mut states, mut out) = (1, usize::MAX, None);
        let mut bulk = corpus::cache("oracle-cards.jsonl");
        while let Some(a) = it.next() {
            match a.as_str() {
                "--game" => game = it.next().context("--game needs a number")?.parse()?,
                "--states" => states = it.next().context("--states needs a number")?.parse()?,
                "--out" => out = Some(it.next().context("--out needs a prefix")?.clone()),
                "--bulk" => bulk = it.next().context("--bulk needs a path")?.clone(),
                other => bail!("unknown argument {other}\n{USAGE}"),
            }
        }
        let out = out.context("--out needs a prefix")?;
        let dir = arena_dir();
        let lines: Vec<String> =
            fs::read_to_string(dir.join("matches").join(format!("{id}.jsonl")))?
                .lines()
                .map(str::to_string)
                .collect();
        let db = arena::CardDb::from_tsv(&fs::read_to_string(dir.join("cards.tsv"))?);
        let (kept, ids) = arena::fixture(&lines, game, states)?;
        let text = kept.join("\n") + "\n";
        fs::write(format!("{out}.jsonl"), &text)?;
        let db = db.subset(&ids);
        fs::write(format!("{out}.cards.tsv"), db.to_tsv())?;
        // The Scryfall cards the fixture names, so a test can give the
        // engine their text without the bulk file: public data, cut to
        // the fields `BulkCard` keeps.
        let imported = arena::import(&id, &kept, &db)?;
        let named: BTreeSet<String> = imported
            .log
            .games
            .iter()
            .flat_map(|g| &g.entries)
            .flat_map(|e| match &e.event {
                log::Event::State(s) => s
                    .players
                    .iter()
                    .flat_map(|p| {
                        let hand = match &p.hand {
                            log::Hand::Seen(cs) => cs.clone(),
                            log::Hand::Unseen(_) => Vec::new(),
                        };
                        let field = p.battlefield.iter().filter_map(|x| match x {
                            log::Permanent::Card(c) => Some(c.clone()),
                            _ => None,
                        });
                        hand.into_iter().chain(p.graveyard.clone()).chain(field)
                    })
                    .map(|c| c.name().to_string())
                    .collect::<Vec<_>>(),
                ev => ev
                    .cards()
                    .into_iter()
                    .map(|c| c.name().to_string())
                    .collect(),
            })
            .collect();
        let oracle = write_oracle(&bulk, &named, &format!("{out}.oracle.jsonl"))?;
        eprintln!(
            "{out}.jsonl: {} lines, {} bytes; {} ids in {out}.cards.tsv; {} of {} names in {out}.oracle.jsonl",
            kept.len(),
            text.len(),
            ids.len(),
            oracle.len(),
            named.len()
        );
        Ok(())
    }

    /// The Scryfall cards of these names, by their own or a face's, cut
    /// to the fields `BulkCard` keeps, written one a line so a test can
    /// give the engine their text without the bulk file. They are public
    /// data. How many were written.
    fn write_oracle(bulk: &str, named: &BTreeSet<String>, path: &str) -> Result<Vec<String>> {
        let bulk_text = fs::read_to_string(bulk).with_context(|| format!("reading {bulk}"))?;
        let mut oracle = Vec::new();
        for line in bulk_text.lines() {
            let Ok(card) = facet_json::from_str::<BulkCard>(line) else {
                continue;
            };
            let faces = card
                .card_faces
                .iter()
                .flatten()
                .filter_map(|f| f.name.clone());
            if std::iter::once(card.name.clone())
                .chain(faces)
                .any(|n| named.contains(&n))
            {
                oracle.push(facet_json::to_string(&card).map_err(|e| anyhow::anyhow!("{e}"))?);
            }
        }
        fs::write(path, oracle.join("\n") + "\n")?;
        Ok(oracle)
    }

    /// `fixture GAME --lines K --out PREFIX`: a cached Magic Online game's
    /// first K lines as a test fixture, `PREFIX.txt`, with the cards they
    /// name in `PREFIX.oracle.jsonl`. Nothing of who played is kept: the
    /// players are `P1`, `P2`, … in the header's order, the comment and
    /// the event notes are gone, the game id is `log::FIXTURE_GAME`, and
    /// chat and spectators' lines are dropped. A line the log doesn't read
    /// may hold anything, so a game with one in its first K is refused.
    fn fixture(args: &[String]) -> Result<()> {
        let mut it = args.iter();
        let id: u64 = it
            .next()
            .context("fixture needs a game id")?
            .parse()
            .context("a game id is a number")?;
        let (mut keep, mut out) = (usize::MAX, None);
        let mut bulk = corpus::cache("oracle-cards.jsonl");
        while let Some(a) = it.next() {
            match a.as_str() {
                "--lines" => keep = it.next().context("--lines needs a number")?.parse()?,
                "--out" => out = Some(it.next().context("--out needs a prefix")?.clone()),
                "--bulk" => bulk = it.next().context("--bulk needs a path")?.clone(),
                other => bail!("unknown argument {other}\n{USAGE}"),
            }
        }
        let out = out.context("--out needs a prefix")?;
        let rooms = [Rooms::TwoPlayer, Rooms::Commander];
        let mut found = None;
        for rooms in rooms {
            let (all, _) = load_matches(Source::Mtgo(rooms))?;
            found = all.into_iter().find(|m| m.games.iter().any(|g| g.id == id));
            if found.is_some() {
                break;
            }
        }
        let m = found.with_context(|| format!("no cached game {id}"))?;
        let g = m
            .games
            .iter()
            .find(|g| g.id == id)
            .expect("found by its id");
        let seats: Vec<String> = (1..=m.players.len()).map(|k| format!("P{k}")).collect();
        let mut text = format!(
            "{}\nfixture\n{}\n{}\n\n== Game 1 ({}) ==\n",
            m.format,
            m.flags.join(","),
            seats.join(","),
            log::FIXTURE_GAME
        );
        let mut named = BTreeSet::new();
        for e in g.entries.iter().take(keep) {
            match &e.event {
                log::Event::Chat { .. } | log::Event::Watching { .. } => continue,
                log::Event::Unrecognised(_) => {
                    bail!("game {id} has a line the log doesn't read in its first {keep}")
                }
                ev => named.extend(ev.cards().into_iter().map(|c| c.name().to_string())),
            }
            if let Some(t) = e.time {
                text.push_str(&format!("[{:02}:{:02}:{:02}] ", t.hour, t.minute, t.second));
            }
            text.push_str(&anonymise(&e.text, &m.players));
            text.push('\n');
        }
        fs::write(format!("{out}.txt"), &text)?;
        let oracle = write_oracle(&bulk, &named, &format!("{out}.oracle.jsonl"))?;
        eprintln!(
            "{out}.txt: {} bytes; {} of {} names in {out}.oracle.jsonl",
            text.len(),
            oracle.len(),
            named.len()
        );
        Ok(())
    }

    /// Every match `arena pull` kept, imported, and how many didn't read.
    fn arena_matches() -> Result<(Vec<arena::Imported>, usize)> {
        let dir = arena_dir();
        let cards = dir.join("cards.tsv");
        let db = arena::CardDb::from_tsv(
            &fs::read_to_string(&cards)
                .with_context(|| format!("reading {}: run `arena pull` first", cards.display()))?,
        );
        let mut paths: Vec<PathBuf> = fs::read_dir(dir.join("matches"))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
            .collect();
        paths.sort();
        let mut out = Vec::new();
        let mut malformed = 0;
        for path in paths {
            let Some(id) = path
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(arena::MatchId::new)
            else {
                continue;
            };
            let lines: Vec<String> = fs::read_to_string(&path)?
                .lines()
                .map(str::to_string)
                .collect();
            match arena::import(&id, &lines, &db) {
                Ok(m) => out.push(m),
                Err(e) => {
                    eprintln!("{id}: {e}");
                    malformed += 1;
                }
            }
        }
        Ok((out, malformed))
    }
}
