// WPT reftest runner (docs/wpt-reftest.md).
//
//   cargo run --release -p mb-agent --example wpt_reftest -- \
//       WPT_DIR OUT_DIR [--expect FILE] DIR…
//
// Normally driven by scripts/wpt-reftest.sh. Every reftest under the DIRs
// (paths relative to WPT_DIR, e.g. `css/css-flexbox`) is loaded the way an
// agent would (AgentBrowser::navigate, system and page fonts, virtual
// clock) at 800×600 from a loopback server this runner starts over
// WPT_DIR, and compared with its references by the WPT rules
// (web-platform-tests.org/writing-tests/reftests.html):
//   * any one `rel=match` reference must match, every `rel=mismatch` one
//     must differ; a reference with references of its own is a chain —
//     it must pass against those too;
//   * `<meta name=fuzzy>` allows a per-channel difference and a count of
//     differing pixels (ranges, optional `ref-url:` prefix);
//   * a root `class="reftest-wait"` is waited out.
// Our own verdicts on top:
//   BLANK    test and reference matched but the test drew one flat colour
//            — the blank-vs-blank "pass" a broken parse produces, not
//            counted as a pass
//   ERROR    the test or a reference did not load (error page)
//   TIMEOUT  `reftest-wait` was never removed
//   CRASH    the engine panicked (the browser is rebuilt, the run goes on)
//
// Writes OUT_DIR/results.tsv (path, status, max channel difference,
// differing pixels, note) and OUT_DIR/summary.tsv (per DIR), prints the
// summary, and with --expect the tests whose status changed. Exit status
// 1 when an expected PASS no longer passes.
//
// For diagnosis (off by default): MB_WPT_ONLY=part,part runs only the
// tests whose path holds one of the parts; MB_WPT_DUMP=DIR writes every
// page drawn (tests and references) to DIR as an 800×600 PPM named after
// its path — 1.4MB each, so pair it with MB_WPT_ONLY.

use mb_agent::{AgentBrowser, AgentConfig, ApproveMode, ClockMode};
use std::{
    collections::{BTreeMap, HashMap},
    fmt::Write as _,
    fs,
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    panic::{self, AssertUnwindSafe},
    path::{Component, Path, PathBuf},
    process::ExitCode,
    thread,
    time::{Duration, Instant},
};

const WIDTH: usize = 800;
const HEIGHT: usize = 600;
/// References of references followed at most this deep.
const MAX_CHAIN: usize = 4;
/// Settles (each up to the settle timeout of virtual time and frames)
/// spent waiting for `reftest-wait` to go.
const WAIT_SETTLES: usize = 20;
const TEST_EXTENSIONS: &[&str] = &["html", "htm", "xht", "xhtml"];

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let (Some(wpt), Some(out)) = (args.next(), args.next()) else {
        eprintln!("usage: wpt_reftest WPT_DIR OUT_DIR [--expect FILE] DIR…");
        return ExitCode::from(2);
    };
    let wpt = PathBuf::from(wpt);
    let out = PathBuf::from(out);
    let mut expect = None;
    let mut dirs = Vec::new();
    while let Some(arg) = args.next() {
        if arg == "--expect" {
            expect = args.next();
        } else {
            dirs.push(arg.trim_end_matches('/').to_string());
        }
    }
    if dirs.is_empty() {
        eprintln!("no test folders given");
        return ExitCode::from(2);
    }
    fs::create_dir_all(&out).expect("create OUT_DIR");

    // A folder missing from the checkout must not turn into a green run
    // that simply compared nothing.
    let mut tests = Vec::new();
    for dir in &dirs {
        let before = tests.len();
        if let Err(error) = collect_tests(&wpt, Path::new(dir), &mut tests) {
            eprintln!("{error}");
            return ExitCode::from(2);
        }
        let found = tests.len() - before;
        if found == 0 {
            eprintln!("{dir}: no reftests found");
            return ExitCode::from(2);
        }
        eprintln!("{dir}: {found} reftests");
    }

    tests.retain(|t| selected(t));
    let base = serve(wpt.clone());
    let mut runner = Runner::new(&base, &wpt);
    let started = Instant::now();
    let mut results = Vec::new();
    for (i, path) in tests.iter().enumerate() {
        let result = match panic::catch_unwind(AssertUnwindSafe(|| runner.run(path))) {
            Ok(result) => result,
            Err(payload) => {
                runner = Runner::new(&base, &wpt);
                TestResult::status("CRASH", &panic_message(payload.as_ref()))
            }
        };
        results.push((path.clone(), result));
        if (i + 1) % 100 == 0 {
            eprintln!("{}/{} ({:.0?})", i + 1, tests.len(), started.elapsed());
        }
    }
    eprintln!("{} tests in {:.1?}", tests.len(), started.elapsed());

    let mut tsv = String::from("path\tstatus\tmax_diff\tpixels\tnote\n");
    for (path, r) in &results {
        let _ = writeln!(
            tsv,
            "{path}\t{}\t{}\t{}\t{}",
            r.status,
            r.max_diff,
            r.pixels,
            r.note.replace(['\t', '\n'], " ")
        );
    }
    fs::write(out.join("results.tsv"), tsv).expect("write results.tsv");

    let summary = summarize(&dirs, &results);
    fs::write(out.join("summary.tsv"), &summary).expect("write summary.tsv");
    print!("{summary}");

    match expect {
        Some(file) if Path::new(&file).exists() => {
            match compare_expectations(&file, &dirs, &results) {
                Ok(true) => ExitCode::from(1),
                Ok(false) => ExitCode::SUCCESS,
                // An unreadable baseline must not pass as "nothing expected".
                Err(error) => {
                    eprintln!("cannot read expectations {file}: {error}");
                    ExitCode::from(2)
                }
            }
        }
        Some(file) => {
            println!("(no expectations file {file} yet)");
            ExitCode::SUCCESS
        }
        None => ExitCode::SUCCESS,
    }
}

// ---------------------------------------------------------------------
// Finding tests
// ---------------------------------------------------------------------

/// Reftests under `dir` (relative to `wpt`), as `/`-joined paths, in
/// sorted order. Mirrors the WPT manifest's split: references, support
/// files and other test types (`-manual`, `-crash`, `-visual`, and
/// `-print`, which needs paged media) are not tests.
fn collect_tests(wpt: &Path, dir: &Path, out: &mut Vec<String>) -> Result<(), String> {
    let unreadable = |e: std::io::Error| format!("cannot read {}: {e}", wpt.join(dir).display());
    let mut entries = Vec::new();
    for entry in fs::read_dir(wpt.join(dir)).map_err(unreadable)? {
        entries.push(entry.map_err(unreadable)?.path());
    }
    entries.sort();
    for full in entries {
        let Ok(rel) = full.strip_prefix(wpt) else {
            continue;
        };
        let name = rel
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if full.is_dir() {
            if !matches!(
                name.as_str(),
                "support" | "reference" | "references" | "resources" | "tools" | "crashtests"
            ) {
                collect_tests(wpt, rel, out)?;
            }
            continue;
        }
        let Some((stem, ext)) = name.rsplit_once('.') else {
            continue;
        };
        if !TEST_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str())
            || name.starts_with("ref-")
            || name.starts_with("notref-")
        {
            continue;
        }
        let flag = stem.rsplit('-').next().unwrap_or("");
        if matches!(
            flag,
            "ref" | "notref" | "manual" | "crash" | "visual" | "print"
        ) {
            continue;
        }
        let path = rel_path(rel);
        let bytes = fs::read(&full).map_err(|e| format!("cannot read {}: {e}", full.display()))?;
        if !references(&String::from_utf8_lossy(&bytes)).is_empty() {
            out.push(path);
        }
    }
    Ok(())
}

fn rel_path(rel: &Path) -> String {
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Relation {
    Match,
    Mismatch,
}

/// The `<link rel=match|mismatch href>`s of a test or reference source.
fn references(source: &str) -> Vec<(Relation, String)> {
    let source = active_markup(source);
    let mut refs = Vec::new();
    for tag in tags(&source, "link") {
        let attrs = attributes(tag);
        let Some(href) = attrs.get("href") else {
            continue;
        };
        let rel = attrs.get("rel").map(|r| r.to_ascii_lowercase());
        for token in rel.iter().flat_map(|r| r.split_ascii_whitespace()) {
            match token {
                "match" => refs.push((Relation::Match, href.clone())),
                "mismatch" => refs.push((Relation::Mismatch, href.clone())),
                _ => {}
            }
        }
    }
    refs
}

/// Allowed (per-channel difference, differing pixels) ranges, inclusive.
type Fuzzy = ((u64, u64), (u64, u64));

/// `<meta name=fuzzy content="[ref:]maxDifference=a-b;totalPixels=c-d">`
/// of the file at `path` — keyed by the reference it names, resolved
/// (`None` = any reference).
fn fuzzy_metas(path: &str, source: &str) -> Vec<(Option<String>, Fuzzy)> {
    let source = active_markup(source);
    let mut out = Vec::new();
    for tag in tags(&source, "meta") {
        let attrs = attributes(tag);
        if !attrs
            .get("name")
            .is_some_and(|n| n.eq_ignore_ascii_case("fuzzy"))
        {
            continue;
        }
        let Some(content) = attrs.get("content") else {
            continue;
        };
        let (key, values) = match content.rsplit_once(':') {
            Some((url, values)) => match resolve(path, url.trim()) {
                Some(target) => (Some(target), values),
                None => continue,
            },
            None => (None, content.as_str()),
        };
        if let Some(fuzzy) = parse_fuzzy(values) {
            out.push((key, fuzzy));
        }
    }
    out
}

fn parse_fuzzy(values: &str) -> Option<Fuzzy> {
    let mut difference = None;
    let mut pixels = None;
    for (i, part) in values.split(';').enumerate() {
        let (name, range) = match part.split_once('=') {
            Some((name, range)) => (Some(name.trim()), range),
            None => (None, part),
        };
        let range = parse_range(range)?;
        match (name, i) {
            (Some("maxDifference"), _) | (None, 0) => difference = Some(range),
            (Some("totalPixels"), _) | (None, 1) => pixels = Some(range),
            _ => return None,
        }
    }
    Some((difference?, pixels?))
}

/// `a-b` (inclusive) or `n` — which WPT's manifest reads as `n-n`.
fn parse_range(range: &str) -> Option<(u64, u64)> {
    let range = range.trim();
    match range.split_once('-') {
        Some((low, high)) => Some((low.trim().parse().ok()?, high.trim().parse().ok()?)),
        None => {
            let n = range.parse().ok()?;
            Some((n, n))
        }
    }
}

/// `source` with comments and `<script>`/`<style>`/`<textarea>`/`<title>`
/// contents blanked (same length, ASCII spaces), so tags written there —
/// a commented-out `<link rel=mismatch>`, a string in a script — are not
/// read as markup. An unclosed comment or raw-text element runs to the end,
/// as in the HTML tokenizer.
fn active_markup(source: &str) -> String {
    let lower = source.to_ascii_lowercase();
    let mut out = source.as_bytes().to_vec();
    let mut blank = |from: usize, to: usize| out[from..to].fill(b' ');
    let mut at = 0;
    while at < lower.len() {
        let Some(open) = lower[at..].find('<').map(|i| at + i) else {
            break;
        };
        let rest = &lower[open..];
        if let Some(comment) = rest.strip_prefix("<!--") {
            let end = comment
                .find("-->")
                .map_or(lower.len(), |i| open + 4 + i + 3);
            blank(open, end);
            at = end;
            continue;
        }
        let raw = ["script", "style", "textarea", "title"]
            .into_iter()
            .find(|name| {
                rest[1..].starts_with(name)
                    && rest
                        .as_bytes()
                        .get(1 + name.len())
                        .is_some_and(|b| b.is_ascii_whitespace() || *b == b'>' || *b == b'/')
            });
        let Some(name) = raw else {
            at = open + 1;
            continue;
        };
        let body = rest.find('>').map_or(lower.len(), |i| open + i + 1);
        let close = format!("</{name}");
        let end = lower[body..].find(&close).map_or(lower.len(), |i| body + i);
        blank(body, end);
        at = end.max(open + 1);
    }
    // Blanked ranges start and end on ASCII bytes, so this stays UTF-8.
    String::from_utf8_lossy(&out).into_owned()
}

/// The opening tags `<name …>` in `source`, raw. Good enough for the
/// `<link>`/`<meta>`/root tags of test files — not a parser.
fn tags<'a>(source: &'a str, name: &str) -> Vec<&'a str> {
    let lower = source.to_ascii_lowercase();
    let open = format!("<{name}");
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = lower[from..].find(&open) {
        let at = from + i;
        let after = lower.as_bytes().get(at + open.len()).copied();
        let end = lower[at..].find('>').map_or(lower.len(), |e| at + e + 1);
        if after.is_some_and(|b| b.is_ascii_whitespace() || b == b'>' || b == b'/') {
            out.push(&source[at..end]);
        }
        from = end;
    }
    out
}

/// Attributes of one raw opening tag, names lowercased.
fn attributes(tag: &str) -> HashMap<String, String> {
    let mut attrs = HashMap::new();
    let body = tag
        .trim_start_matches('<')
        .trim_end_matches('>')
        .trim_end_matches('/');
    let mut chars = body.char_indices().peekable();
    // Skip the tag name.
    while chars.next_if(|(_, c)| !c.is_whitespace()).is_some() {}
    loop {
        while chars.next_if(|(_, c)| c.is_whitespace()).is_some() {}
        let Some(&(start, _)) = chars.peek() else {
            break;
        };
        while chars
            .next_if(|(_, c)| !c.is_whitespace() && *c != '=')
            .is_some()
        {}
        let end = chars.peek().map_or(body.len(), |&(i, _)| i);
        let name = body[start..end].to_ascii_lowercase();
        while chars.next_if(|(_, c)| c.is_whitespace()).is_some() {}
        let mut value = String::new();
        if chars.next_if(|(_, c)| *c == '=').is_some() {
            while chars.next_if(|(_, c)| c.is_whitespace()).is_some() {}
            match chars.peek().map(|&(_, c)| c) {
                Some(q @ ('"' | '\'')) => {
                    chars.next();
                    for (_, c) in chars.by_ref() {
                        if c == q {
                            break;
                        }
                        value.push(c);
                    }
                }
                _ => {
                    while let Some((_, c)) = chars.next_if(|(_, c)| !c.is_whitespace()) {
                        value.push(c);
                    }
                }
            }
        }
        if name.is_empty() {
            chars.next();
            continue;
        }
        attrs.entry(name).or_insert(value);
    }
    attrs
}

/// `href` from the file at `from` (both WPT-root-relative) → the target's
/// root-relative path, query and fragment kept. `None` if it leaves the
/// root or is another origin.
fn resolve(from: &str, href: &str) -> Option<String> {
    if href.contains("://") || href.starts_with("//") {
        return None;
    }
    let (path, suffix) = match href.find(['?', '#']) {
        Some(i) => (&href[..i], &href[i..]),
        None => (href, ""),
    };
    if path.is_empty() {
        // `?query` / `#fragment`: the same document.
        return Some(format!("{}{suffix}", without_suffix(from)));
    }
    let mut parts: Vec<&str> = if path.starts_with('/') {
        Vec::new()
    } else {
        let mut dir: Vec<&str> = from.split('/').collect();
        dir.pop();
        dir
    };
    for segment in path.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            s => parts.push(s),
        }
    }
    Some(format!("{}{suffix}", parts.join("/")))
}

fn without_suffix(path: &str) -> &str {
    path.find(['?', '#']).map_or(path, |i| &path[..i])
}

// ---------------------------------------------------------------------
// Running one test
// ---------------------------------------------------------------------

struct TestResult {
    status: &'static str,
    max_diff: u64,
    pixels: u64,
    note: String,
}

impl TestResult {
    fn status(status: &'static str, note: &str) -> Self {
        Self {
            status,
            max_diff: 0,
            pixels: 0,
            note: note.to_string(),
        }
    }
}

struct Shot {
    pixels: Vec<u32>,
}

impl Shot {
    fn flat(&self) -> bool {
        self.pixels.windows(2).all(|w| w[0] == w[1])
    }
}

enum Verdict {
    Pass,
    Fail,
    /// A load error or `reftest-wait` timeout, with its status.
    Broken(&'static str, String),
}

/// What the top-level comparison reports.
#[derive(Default)]
struct TopMatch {
    /// (max channel difference, differing pixels) against a match reference.
    diff: (u64, u64),
    /// The match reference that passed.
    matched: Option<String>,
}

struct Runner<'a> {
    browser: AgentBrowser,
    base: &'a str,
    wpt: &'a Path,
}

impl<'a> Runner<'a> {
    fn new(base: &'a str, wpt: &'a Path) -> Self {
        let browser = AgentBrowser::new(AgentConfig {
            viewport_width: WIDTH,
            viewport_height: HEIGHT,
            approve: ApproveMode::Auto,
            allow_origins: vec![base.to_string()],
            clock: ClockMode::Virtual,
            // Ahem and other test fonts come in through `@font-face`; page
            // fonts load only with this on.
            system_fonts: true,
            settle_timeout: Duration::from_secs(10),
            ..AgentConfig::default()
        });
        Self { browser, base, wpt }
    }

    fn run(&mut self, path: &str) -> TestResult {
        let mut shots = HashMap::new();
        let test = match self.shoot(path) {
            Ok(shot) => shot,
            Err((status, note)) => return TestResult::status(status, &note),
        };
        let flat = test.flat();
        shots.insert(path.to_string(), test);
        let mut top = TopMatch::default();
        let status = match self.check(path, &mut shots, 0, &mut top) {
            // Blank-vs-blank: the reference that matched is flat too. A flat
            // test that only had to differ from a mismatch reference drew
            // something else, so it is not this case.
            Verdict::Pass
                if flat
                    && top
                        .matched
                        .as_ref()
                        .is_some_and(|r| shots.get(r).is_some_and(Shot::flat)) =>
            {
                "BLANK"
            }
            Verdict::Pass => "PASS",
            Verdict::Fail => "FAIL",
            Verdict::Broken(status, note) => return TestResult::status(status, &note),
        };
        TestResult {
            status,
            max_diff: top.diff.0,
            pixels: top.diff.1,
            note: String::new(),
        }
    }

    /// `node` (already shot) against its references, recursively. At the
    /// top (`depth` 0) `top` gets the match reference that passed and its
    /// comparison — or the first match reference's when none did.
    fn check(
        &mut self,
        node: &str,
        shots: &mut HashMap<String, Shot>,
        depth: usize,
        top: &mut TopMatch,
    ) -> Verdict {
        let source = self.source(node);
        let refs = references(&source);
        if refs.is_empty() || depth >= MAX_CHAIN {
            return Verdict::Pass;
        }
        let fuzzy = fuzzy_metas(node, &source);
        let mut any_match = false;
        let mut matched = false;
        // A match alternative that would not load only decides the
        // verdict when no other alternative passes; a mismatch reference
        // must always load.
        let mut broken_match = None;
        for (relation, href) in refs {
            if relation == Relation::Match && matched {
                continue;
            }
            let target = match resolve(node, &href) {
                Some(target) => target,
                None => {
                    let broken =
                        Verdict::Broken("ERROR", format!("reference out of reach: {href}"));
                    match relation {
                        Relation::Mismatch => return broken,
                        Relation::Match => {
                            any_match = true;
                            broken_match.get_or_insert(broken);
                            continue;
                        }
                    }
                }
            };
            if !shots.contains_key(&target) {
                match self.shoot(&target) {
                    Ok(shot) => {
                        shots.insert(target.clone(), shot);
                    }
                    Err((status, note)) => {
                        let broken = Verdict::Broken(status, format!("reference {target}: {note}"));
                        match relation {
                            Relation::Mismatch => return broken,
                            Relation::Match => {
                                any_match = true;
                                broken_match.get_or_insert(broken);
                                continue;
                            }
                        }
                    }
                }
            }
            let (max_diff, pixels) = difference(&shots[node], &shots[&target]);
            let allowed = fuzzy_for(&fuzzy, &target);
            match relation {
                // Equal within the fuzz is a failure (wptrunner applies the
                // allowance both ways).
                Relation::Mismatch => {
                    if within(max_diff, pixels, allowed) {
                        return Verdict::Fail;
                    }
                    // The reference's own chain must hold too.
                    match self.check(&target, shots, depth + 1, &mut TopMatch::default()) {
                        Verdict::Pass => {}
                        other => return other,
                    }
                }
                Relation::Match => {
                    if depth == 0 && !any_match {
                        top.diff = (max_diff, pixels);
                    }
                    any_match = true;
                    if within(max_diff, pixels, allowed) {
                        match self.check(&target, shots, depth + 1, &mut TopMatch::default()) {
                            Verdict::Pass => {
                                matched = true;
                                if depth == 0 {
                                    top.diff = (max_diff, pixels);
                                    top.matched = Some(target);
                                }
                            }
                            Verdict::Fail => {}
                            broken => {
                                broken_match.get_or_insert(broken);
                            }
                        }
                    }
                }
            }
        }
        match (any_match, matched, broken_match) {
            (true, false, Some(broken)) => broken,
            (true, false, None) => Verdict::Fail,
            _ => Verdict::Pass,
        }
    }

    fn source(&self, path: &str) -> String {
        fs::read(self.wpt.join(without_suffix(path)))
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default()
    }

    fn shoot(&mut self, path: &str) -> Result<Shot, (&'static str, String)> {
        let url = format!("{}/{path}", self.base);
        self.browser
            .navigate(&url)
            .map_err(|e| ("ERROR", format!("{e:?}")))?;
        // `navigate` returns after the settle budget even if the load is
        // still running — the previous page would be on screen.
        let mut settles = 0;
        while self.browser.state().has_pending_navigation() {
            if settles == WAIT_SETTLES {
                return Err(("TIMEOUT", "navigation never finished".into()));
            }
            self.browser.settle();
            settles += 1;
        }
        let Some(current) = self.browser.state().current_url.as_ref() else {
            return Err(("ERROR", self.browser.state().status_text.clone()));
        };
        let landed = current.to_string();
        let wanted = mb_page::net::Url::parse(&url).map_or(url.clone(), |u| u.to_string());
        if without_suffix(&landed) != without_suffix(&wanted) {
            return Err(("ERROR", format!("landed on {landed}")));
        }
        let mut waited = 0;
        while self.root_waits() {
            if waited == WAIT_SETTLES {
                return Err(("TIMEOUT", "reftest-wait never removed".into()));
            }
            self.browser.settle();
            waited += 1;
        }
        let pixels = self.browser.screenshot().pixels;
        if let Ok(dir) = std::env::var("MB_WPT_DUMP") {
            // Diagnosis only: a failed write is not the run's business.
            let mut ppm = format!("P6 {WIDTH} {HEIGHT} 255\n").into_bytes();
            for p in &pixels {
                ppm.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8]);
            }
            let _ = fs::write(Path::new(&dir).join(path.replace('/', "_") + ".ppm"), ppm);
        }
        Ok(Shot { pixels })
    }

    /// The root element still has class `reftest-wait`.
    fn root_waits(&self) -> bool {
        let document = self.browser.state().parsed_document.borrow();
        document
            .document_element()
            .or_else(|| document.roots().first().copied())
            .and_then(|root| document.element_data(root))
            .and_then(|e| e.attributes.get("class"))
            .is_some_and(|class| class.split_ascii_whitespace().any(|c| c == "reftest-wait"))
    }
}

/// The fuzzy allowance against reference `target` (resolved): a meta
/// keyed to it first, then an unkeyed one, else exact.
fn fuzzy_for(metas: &[(Option<String>, Fuzzy)], target: &str) -> Fuzzy {
    metas
        .iter()
        .find(|(key, _)| key.as_deref() == Some(target))
        .or_else(|| metas.iter().find(|(key, _)| key.is_none()))
        .map_or(((0, 0), (0, 0)), |(_, f)| *f)
}

/// Equal within `fuzzy` — wptrunner's `check_pass`.
fn within(max_diff: u64, pixels: u64, ((dl, dh), (pl, ph)): Fuzzy) -> bool {
    (pixels == 0 && pl == 0)
        || (max_diff == 0 && dl == 0)
        || ((dl..=dh).contains(&max_diff) && (pl..=ph).contains(&pixels))
}

/// (largest per-channel difference, number of differing pixels).
fn difference(a: &Shot, b: &Shot) -> (u64, u64) {
    if a.pixels.len() != b.pixels.len() {
        return (255, a.pixels.len().max(b.pixels.len()) as u64);
    }
    let mut max = 0;
    let mut count = 0;
    for (x, y) in a.pixels.iter().zip(&b.pixels) {
        if x != y {
            count += 1;
            for shift in [0, 8, 16] {
                let d = ((x >> shift) & 0xff).abs_diff((y >> shift) & 0xff);
                max = max.max(u64::from(d));
            }
        }
    }
    (max, count)
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "panic".into())
}

// ---------------------------------------------------------------------
// Reporting
// ---------------------------------------------------------------------

const STATUSES: &[&str] = &["PASS", "FAIL", "BLANK", "ERROR", "TIMEOUT", "CRASH"];

fn summarize(dirs: &[String], results: &[(String, TestResult)]) -> String {
    let mut out = String::from("dir\ttests");
    for s in STATUSES {
        let _ = write!(out, "\t{s}");
    }
    out.push_str("\tpass_rate\n");
    let mut rows: Vec<(&str, Vec<&TestResult>)> = dirs
        .iter()
        .map(|d| {
            let prefix = format!("{d}/");
            let rs = results
                .iter()
                .filter(|(p, _)| p.starts_with(&prefix))
                .map(|(_, r)| r)
                .collect();
            (d.as_str(), rs)
        })
        .collect();
    rows.push(("total", results.iter().map(|(_, r)| r).collect()));
    for (dir, rs) in rows {
        let _ = write!(out, "{dir}\t{}", rs.len());
        for s in STATUSES {
            let _ = write!(out, "\t{}", rs.iter().filter(|r| r.status == *s).count());
        }
        let pass = rs.iter().filter(|r| r.status == "PASS").count();
        let rate = if rs.is_empty() {
            0.0
        } else {
            pass as f64 * 100.0 / rs.len() as f64
        };
        let _ = writeln!(out, "\t{rate:.1}%");
    }
    out
}

/// Print what changed against the expectations file; true if an
/// expected PASS no longer passes — or is no longer run although its
/// folder was (a test that vanished from the checkout).
/// The test is in this run's MB_WPT_ONLY selection (every test without it).
fn selected(path: &str) -> bool {
    match std::env::var("MB_WPT_ONLY") {
        Ok(only) => only.split(',').any(|part| path.contains(part)),
        Err(_) => true,
    }
}

fn compare_expectations(
    file: &str,
    dirs: &[String],
    results: &[(String, TestResult)],
) -> std::io::Result<bool> {
    let text = fs::read_to_string(file)?;
    let expected: BTreeMap<&str, &str> = text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|l| l.split_once('\t'))
        .map(|(p, s)| (p, s.trim()))
        .collect();
    let mut fixed = Vec::new();
    let mut broken = Vec::new();
    let mut changed = Vec::new();
    let mut new = 0;
    let ran: std::collections::HashSet<&str> = results.iter().map(|(p, _)| p.as_str()).collect();
    for (&path, &was) in &expected {
        let in_scope = dirs.iter().any(|d| path.starts_with(&format!("{d}/"))) && selected(path);
        if in_scope && !ran.contains(path) {
            let line = format!("{path} ({was} → not run)");
            if was == "PASS" {
                broken.push(line);
            } else {
                changed.push(line);
            }
        }
    }
    for (path, r) in results {
        match expected.get(path.as_str()) {
            None => new += 1,
            Some(&was) if was == r.status => {}
            Some(&"PASS") => broken.push(format!("{path} (PASS → {})", r.status)),
            Some(&was) if r.status == "PASS" => fixed.push(format!("{path} ({was} → PASS)")),
            Some(&was) => changed.push(format!("{path} ({was} → {})", r.status)),
        }
    }
    println!(
        "\nvs {file}: newly passing {}, newly failing {}, other changes {}, not in file {new}",
        fixed.len(),
        broken.len(),
        changed.len()
    );
    for (mark, list) in [("+", &fixed), ("-", &broken), ("~", &changed)] {
        for line in list {
            println!("  {mark} {line}");
        }
    }
    Ok(!broken.is_empty())
}

// ---------------------------------------------------------------------
// Loopback file server
// ---------------------------------------------------------------------

/// Serve `root` on 127.0.0.1 (a free port) from a background thread;
/// returns the base URL. GET only, one thread per connection, the WPT
/// server's MIME types for what reftests load. No `.sub.` substitution or
/// `.headers` files — tests that need them fail here.
fn serve(root: PathBuf) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let root = root.clone();
            thread::spawn(move || {
                let _ = respond(&root, stream);
            });
        }
    });
    base
}

fn respond(root: &Path, mut stream: TcpStream) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line == "\r\n" || line == "\n" {
            break;
        }
    }
    let target = request_line.split_whitespace().nth(1).unwrap_or("/");
    let path = percent_decode(without_suffix(target));
    let file = safe_join(root, &path);
    let (status, content_type, body) = match file.and_then(|f| fs::read(&f).ok().map(|b| (f, b))) {
        Some((file, body)) => ("200 OK", mime(&file), body),
        None => ("404 Not Found", "text/plain", b"not found".to_vec()),
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(&body)
}

/// `root` + a URL path, refusing anything that climbs out.
fn safe_join(root: &Path, url_path: &str) -> Option<PathBuf> {
    let rel = Path::new(url_path.trim_start_matches('/'));
    if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return None;
    }
    let full = root.join(rel);
    full.is_file().then_some(full)
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(hex) = s.get(i + 1..i + 3)
            && let Ok(b) = u8::from_str_radix(hex, 16)
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn mime(file: &Path) -> &'static str {
    let ext = file
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "xht" | "xhtml" => "application/xhtml+xml",
        "css" => "text/css",
        "js" => "text/javascript",
        "png" => "image/png",
        "gif" => "image/gif",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}
