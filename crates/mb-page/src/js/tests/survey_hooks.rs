// 10th survey diagnostics (docs/compat-survey10.md "진단"): the prelude
// that logs missing names, and the watchdog that stops a stuck loop.

use super::*;
use crate::js::survey_hooks;

const MISSING_NAMES: &str = include_str!("../../../../../scripts/survey-missing-names.js");

fn missing_lines(rt: &JsRuntime) -> Vec<String> {
    rt.take_console_messages()
        .into_iter()
        .filter_map(|m| m.text.strip_prefix("[mb-missing] ").map(str::to_string))
        .collect()
}

#[test]
fn missing_names_prelude_logs_lookups_the_engine_cannot_answer() {
    let mut rt = fresh();
    rt.context
        .with(|ctx| survey_hooks::run_prelude(&ctx, MISSING_NAMES));
    assert_eq!(
        rt.execute(
            "var r = [document.visibilityState, 'hidden' in document, navigator.userAgentData,\
                      performance.eventCounts, typeof document.createElement,\
                      document.visibilityState, typeof document.body,\
                      navigator.userAgent === navigator.userAgent];\
             try { bareMissing; } catch (e) { r.push(e.name); }\
             r.join()"
        )
        .unwrap(),
        "\",false,,,function,,object,true,ReferenceError\""
    );
    let lines = missing_lines(&rt);
    for name in [
        "document.visibilityState",
        "document.hidden",
        "navigator.userAgentData",
        "performance.eventCounts",
    ] {
        assert!(lines.iter().any(|l| l == name), "{name} in {lines:?}");
    }
    // Present names aren't logged, each missing one only once, and the
    // global object isn't watched (a bare unknown name still throws).
    assert!(!lines.iter().any(|l| l == "document.createElement"));
    assert_eq!(
        lines
            .iter()
            .filter(|l| *l == "document.visibilityState")
            .count(),
        1,
        "{lines:?}"
    );
    assert!(!lines.iter().any(|l| l.starts_with("window.")), "{lines:?}");
}

#[test]
fn watchdog_reports_a_long_run_once_with_its_script_and_never_stops_it() {
    // A run past the limit gets one line naming its script without the
    // query; the script still finishes (the hook never interrupts, so a
    // page behaves the same with it).
    let mut rt = fresh();
    let lines = Rc::new(RefCell::new(Vec::<String>::new()));
    let sink = lines.clone();
    survey_hooks::install_watchdog(
        &rt.runtime,
        std::time::Duration::from_millis(100),
        move |line| sink.borrow_mut().push(line),
    );
    let started = std::time::Instant::now();
    rt.execute("var quick = 0; for (var i = 0; i < 1000; i++) quick += i;")
        .unwrap();
    assert!(lines.borrow().is_empty(), "short work never reports");
    while started.elapsed() < std::time::Duration::from_millis(30) {}
    rt.execute_with_url(
        "var t0 = Date.now(), n = 0; while (Date.now() - t0 < 400) { n++; } var done = 'yes';",
        "https://example.test/loop.js?token=secret",
    )
    .unwrap();
    assert_eq!(rt.execute("done").unwrap(), "\"yes\"");
    let lines = lines.borrow();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].contains("https://example.test/loop.js"),
        "{lines:?}"
    );
    assert!(
        !lines[0].contains("token"),
        "no query in the line: {lines:?}"
    );
}
