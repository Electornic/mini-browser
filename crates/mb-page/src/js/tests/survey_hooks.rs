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
fn watchdog_interrupts_a_stuck_loop_once_and_names_its_script() {
    let mut rt = fresh();
    survey_hooks::install_watchdog(
        &rt.runtime,
        std::time::Duration::from_millis(150),
        &rt.console,
    );
    let started = std::time::Instant::now();
    let result = rt.execute_with_url("for (;;) {}", "https://example.test/loop.js");
    assert!(result.is_err(), "the loop must be stopped");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "stopped near the limit, took {:?}",
        started.elapsed()
    );
    let errors: Vec<String> = rt
        .take_console_messages()
        .into_iter()
        .filter(|m| m.text.starts_with("[mb-watchdog]"))
        .map(|m| m.text)
        .collect();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("loop.js"), "{errors:?}");
    // The next script runs normally, straight away.
    assert_eq!(rt.execute("1 + 1").unwrap(), "2");
    // Short work never trips it.
    assert_eq!(
        rt.execute("var s = 0; for (var i = 0; i < 100000; i++) s += i; s > 0")
            .unwrap(),
        "true"
    );
}
