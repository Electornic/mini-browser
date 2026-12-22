// WPT testharness runner (docs/wpt-reftest.md "testharness 테스트").
//
//   cargo run --release -p mb-agent --example wpt_testharness -- \
//       WPT_DIR OUT_DIR [--expect FILE] DIR…
//
// Normally driven by scripts/wpt-canvas.sh. Every page under the DIRs that
// loads `testharness.js` (not `-manual`, not worker files) is opened as an
// agent would open it, from a loopback server over WPT_DIR; in place of
// `testharnessreport.js` the server gives one that logs the result, which is
// read from the console. A file passes when every one of its subtests does.
//
//   PASS / FAIL   by the subtests
//   ERROR         the page did not load, or the harness itself failed
//   TIMEOUT       no result
//   CRASH         the engine panicked (the browser is rebuilt)
//
// Writes OUT_DIR/results.tsv (path, status, subtests passed, subtests, the
// first failure), prints a table per folder, and with --expect what changed;
// exit status 1 when an expected PASS no longer passes. MB_WPT_ONLY=part,part
// runs only paths holding one of the parts.

use mb_agent::{AgentBrowser, AgentConfig, ApproveMode, ClockMode, ObserveOptions};
use std::{
    collections::BTreeMap,
    fmt::Write as _,
    fs,
    panic::{self, AssertUnwindSafe},
    path::{Path, PathBuf},
    process::ExitCode,
    time::{Duration, Instant},
};

#[path = "wpt_support/server.rs"]
mod server;

const REPORT: &str = r#"add_completion_callback(function (tests, status) {
  var passed = 0, first = '';
  for (var i = 0; i < tests.length; i++) {
    if (tests[i].status === 0) passed++;
    else if (!first) first = tests[i].name + ': ' + tests[i].message;
  }
  if (status.status !== 0 && !first) first = 'harness: ' + status.message;
  console.log(['MB_WPT', status.status, passed, tests.length, first.replace(/\s+/g, ' ')].join('\t'));
});"#;
/// Settles (each up to the settle timeout of virtual time) spent waiting
/// for the harness to report.
const WAIT_SETTLES: usize = 100;

struct TestResult {
    status: &'static str,
    passed: usize,
    subtests: usize,
    note: String,
}

impl TestResult {
    fn broken(status: &'static str, note: String) -> Self {
        Self {
            status,
            passed: 0,
            subtests: 0,
            note,
        }
    }
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let (Some(wpt), Some(out)) = (args.next(), args.next()) else {
        eprintln!("usage: wpt_testharness WPT_DIR OUT_DIR [--expect FILE] DIR…");
        return ExitCode::from(2);
    };
    let (wpt, out) = (PathBuf::from(wpt), PathBuf::from(out));
    let mut expect = None;
    let mut dirs = Vec::new();
    while let Some(arg) = args.next() {
        if arg == "--expect" {
            expect = args.next();
        } else {
            dirs.push(arg.trim_end_matches('/').to_string());
        }
    }
    fs::create_dir_all(&out).expect("create OUT_DIR");
    let mut tests = Vec::new();
    for dir in &dirs {
        let before = tests.len();
        collect(&wpt, &wpt.join(dir), &mut tests);
        if tests.len() == before {
            eprintln!("{dir}: no testharness tests found");
            return ExitCode::from(2);
        }
    }
    tests.retain(|t| selected(t));
    let base = server::serve(wpt, &[("/resources/testharnessreport.js", REPORT)]);
    let started = Instant::now();
    let mut browser = new_browser(&base);
    let mut results: BTreeMap<String, TestResult> = BTreeMap::new();
    for path in &tests {
        let result = match panic::catch_unwind(AssertUnwindSafe(|| run(&mut browser, &base, path)))
        {
            Ok(result) => result,
            Err(_) => {
                browser = new_browser(&base);
                TestResult::broken("CRASH", String::new())
            }
        };
        results.insert(path.clone(), result);
    }
    eprintln!("{} tests in {:.1?}", tests.len(), started.elapsed());

    let mut tsv = String::from("path\tstatus\tpassed\tsubtests\tnote\n");
    for (path, r) in &results {
        let _ = writeln!(
            tsv,
            "{path}\t{}\t{}\t{}\t{}",
            r.status, r.passed, r.subtests, r.note
        );
    }
    fs::write(out.join("results.tsv"), tsv).expect("write results.tsv");
    summarize(&results);
    match expect {
        Some(file) if Path::new(&file).exists() => compare(&file, &dirs, &results),
        _ => ExitCode::SUCCESS,
    }
}

fn collect(wpt: &Path, dir: &Path, out: &mut Vec<String>) {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .map(|entries| entries.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    entries.sort();
    for path in entries {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if path.is_dir() {
            if !matches!(&*name, "manual" | "resources" | "support" | "tools") {
                collect(wpt, &path, out);
            }
        } else if name.ends_with(".html")
            && !name.contains("-manual")
            && fs::read(&path)
                .is_ok_and(|b| String::from_utf8_lossy(&b).contains("/resources/testharness.js"))
            && let Ok(rel) = path.strip_prefix(wpt)
        {
            out.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
}

fn new_browser(base: &str) -> AgentBrowser {
    AgentBrowser::new(AgentConfig {
        viewport_width: 800,
        viewport_height: 600,
        approve: ApproveMode::Auto,
        allow_origins: vec![base.to_string()],
        clock: ClockMode::Virtual,
        system_fonts: true,
        settle_timeout: Duration::from_secs(5),
        ..AgentConfig::default()
    })
}

fn run(browser: &mut AgentBrowser, base: &str, path: &str) -> TestResult {
    // Left from the page before.
    browser.observe(&ObserveOptions::default());
    let mut console = match browser.navigate(&format!("{base}/{path}")) {
        Ok(observation) => observation.console,
        Err(error) => return TestResult::broken("ERROR", format!("{error:?}")),
    };
    for _ in 0..WAIT_SETTLES {
        for message in &console {
            if let Some(result) = parse_report(&message.text) {
                return result;
            }
        }
        browser.settle();
        console = browser.observe(&ObserveOptions::default()).console;
    }
    TestResult::broken("TIMEOUT", String::new())
}

fn parse_report(line: &str) -> Option<TestResult> {
    let mut parts = line.strip_prefix("MB_WPT\t")?.splitn(4, '\t');
    let harness: u32 = parts.next()?.parse().ok()?;
    let passed = parts.next()?.parse().ok()?;
    let subtests = parts.next()?.parse().ok()?;
    let note = parts.next().unwrap_or("").to_string();
    let status = match harness {
        0 if passed == subtests && subtests > 0 => "PASS",
        0 => "FAIL",
        2 => "TIMEOUT",
        _ => "ERROR",
    };
    Some(TestResult {
        status,
        passed,
        subtests,
        note,
    })
}

fn summarize(results: &BTreeMap<String, TestResult>) {
    let mut rows: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    let mut total = (0, 0);
    for (path, result) in results {
        let dir = path.rsplit_once('/').map_or("", |(dir, _)| dir);
        let pass = usize::from(result.status == "PASS");
        let row = rows.entry(dir).or_default();
        *row = (row.0 + pass, row.1 + 1);
        total = (total.0 + pass, total.1 + 1);
    }
    rows.insert("total", total);
    println!("dir\tpass\ttests\trate");
    for (dir, (pass, tests)) in rows {
        let rate = pass as f64 * 100.0 / tests.max(1) as f64;
        println!("{dir}\t{pass}\t{tests}\t{rate:.1}%");
    }
}

/// The test is in this run's MB_WPT_ONLY selection (every test without it).
fn selected(path: &str) -> bool {
    match std::env::var("MB_WPT_ONLY") {
        Ok(only) => only.split(',').any(|part| path.contains(part)),
        Err(_) => true,
    }
}

fn compare(file: &str, dirs: &[String], results: &BTreeMap<String, TestResult>) -> ExitCode {
    let Ok(text) = fs::read_to_string(file) else {
        eprintln!("cannot read expectations {file}");
        return ExitCode::from(2);
    };
    let expected: BTreeMap<&str, &str> = text
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once('\t'))
        .collect();
    let (mut fixed, mut broken) = (Vec::new(), Vec::new());
    // One that is gone, or that `collect` no longer takes for a test.
    for (&path, _) in expected.iter().filter(|&(_, &was)| was == "PASS") {
        let asked = dirs.iter().any(|d| path.starts_with(&format!("{d}/"))) && selected(path);
        if asked && !results.contains_key(path) {
            broken.push(format!("{path} (PASS → not run)"));
        }
    }
    for (path, result) in results {
        match (expected.get(path.as_str()), result.status) {
            (Some(&"PASS"), now) if now != "PASS" => {
                broken.push(format!("{path} (PASS → {now}) {}", result.note));
            }
            (Some(&was), "PASS") if was != "PASS" => fixed.push(format!("{path} ({was} → PASS)")),
            _ => {}
        }
    }
    println!(
        "\nvs {file}: newly passing {}, newly failing {}",
        fixed.len(),
        broken.len()
    );
    for (mark, list) in [("+", &fixed), ("-", &broken)] {
        for line in list {
            println!("  {mark} {line}");
        }
    }
    if broken.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
