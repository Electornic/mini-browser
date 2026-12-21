// 10th survey diagnostics (docs/compat-survey10.md "진단"): the prelude
// that logs missing names, and the watchdog that stops a stuck loop.

use super::*;
use crate::js::survey_hooks;

const MISSING_NAMES: &str = include_str!("../../../../../scripts/survey-missing-names.js");

#[test]
fn missing_names_prelude_logs_lookups_the_engine_cannot_answer() {
    let mut rt = fresh();
    let sink_lines = Rc::new(RefCell::new(Vec::<String>::new()));
    let sink = sink_lines.clone();
    rt.context.with(|ctx| {
        survey_hooks::run_prelude(&ctx, MISSING_NAMES, move |line| {
            sink.borrow_mut().push(line)
        })
    });
    assert_eq!(
        rt.execute(
            "var r = [document.prerendering, 'webkitHidden' in document, navigator.userAgentData,\
                      performance.eventCounts, typeof document.createElement,\
                      document.prerendering, typeof document.body,\
                      navigator.userAgent === navigator.userAgent];\
             try { bareMissing; } catch (e) { r.push(e.name); }\
             r.join()"
        )
        .unwrap(),
        "\",false,,,function,,object,true,ReferenceError\""
    );
    let lines: Vec<String> = sink_lines
        .borrow()
        .iter()
        .filter_map(|l| l.strip_prefix("[mb-missing] ").map(str::to_string))
        .collect();
    // Nothing went to the console, and the sink is gone after the prelude.
    assert!(rt.take_console_messages().is_empty());
    assert_eq!(
        rt.execute("typeof __mb_survey_stderr").unwrap(),
        "\"undefined\""
    );
    for name in [
        "document.prerendering",
        "document.webkitHidden",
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
            .filter(|l| *l == "document.prerendering")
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
    survey_hooks::install_interrupt_hooks(
        &rt.runtime,
        Some(std::time::Duration::from_millis(100)),
        None,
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
    assert!(lines[0].contains(", check "), "{lines:?}");
}

#[test]
fn stop_at_check_interrupts_that_check_once_and_names_where() {
    // The same page stops at the same point every time (QuickJS counts
    // checks by calls and jumps, not time): the Uncaught line says where
    // the loop is, and later JS runs normally.
    let stop = |n: u64| {
        let mut rt = fresh();
        let lines = Rc::new(RefCell::new(Vec::<String>::new()));
        let sink = lines.clone();
        survey_hooks::install_interrupt_hooks(&rt.runtime, None, Some(n), move |line| {
            sink.borrow_mut().push(line)
        });
        let err = rt
            .execute_with_url(
                "var n = 0;\nfunction spin() { for (;;) { n++; } }\nspin();",
                "https://example.test/core.js?v=1",
            )
            .unwrap_err();
        let n_at_stop = rt.execute("n").unwrap();
        assert_eq!(rt.execute("'after'").unwrap(), "\"after\"");
        (err.summary(), n_at_stop, lines.borrow().clone())
    };
    let (err, first, lines) = stop(3);
    assert!(err.contains("interrupted"), "{err}");
    assert!(err.contains("https://example.test/core.js:2:"), "{err}");
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("stopping JS at check 3"), "{lines:?}");
    assert!(!lines[0].contains("v=1"), "{lines:?}");
    let (_, again, _) = stop(3);
    assert_eq!(first, again, "the same check is the same point");
    let (_, later, _) = stop(6);
    assert_ne!(first, later);
}

#[test]
fn stop_at_check_inside_a_timer_or_microtask_still_names_where() {
    // Codex 1차: a loop in a callback is stopped past the runners' own
    // `catch` — the host call reports it, located like a script's.
    for (kind, source) in [
        (
            "timer",
            "setTimeout(function spin() {\n  for (;;) { n++; } }, 0);",
        ),
        (
            "microtask",
            "Promise.resolve().then(function spin() {\n  for (;;) { n++; } });",
        ),
    ] {
        let mut rt = fresh();
        survey_hooks::install_interrupt_hooks(&rt.runtime, None, Some(5), |_| {});
        rt.execute_with_url(
            &format!("var n = 0;\n{source}"),
            "https://example.test/cb.js",
        )
        .unwrap();
        rt.drain_pending_jobs();
        let uncaught: Vec<String> = rt
            .take_console_messages()
            .into_iter()
            .map(|m| m.text)
            .filter(|t| t.starts_with("Uncaught in script: "))
            .collect();
        assert_eq!(uncaught.len(), 1, "{kind}: {uncaught:?}");
        assert!(uncaught[0].contains("interrupted"), "{kind}: {uncaught:?}");
        assert!(
            uncaught[0].contains("https://example.test/cb.js:3:"),
            "{kind}: {uncaught:?}"
        );
        assert_eq!(rt.execute("'after'").unwrap(), "\"after\"", "{kind}");
    }
}

#[test]
fn stop_at_check_in_a_host_call_whose_result_is_ignored_still_names_where() {
    // s10-4: twitch's loop ran under a host call that drops its result (a
    // settler or hook — their own JS catches page errors); the stop was
    // swallowed there. It is kept and reported at the next drain. A plain
    // exception escaping such a call stays unreported, as before.
    let mut rt = fresh();
    survey_hooks::install_interrupt_hooks(&rt.runtime, None, Some(5), |_| {});
    rt.execute_with_url(
        "var n = 0;\nglobalThis.__mb_test_hook = function () {\n  for (;;) { n++; } };\n\
         globalThis.__mb_test_throw = function () { throw new Error('plain'); };",
        "https://example.test/hook.js",
    )
    .unwrap();
    rt.call_hook("__mb_test_throw", ());
    rt.drain_pending_jobs();
    assert!(rt.take_console_messages().is_empty());
    rt.call_hook("__mb_test_hook", ());
    rt.drain_pending_jobs();
    let uncaught: Vec<String> = rt
        .take_console_messages()
        .into_iter()
        .map(|m| m.text)
        .filter(|t| t.starts_with("Uncaught in script: "))
        .collect();
    assert_eq!(uncaught.len(), 1, "{uncaught:?}");
    assert!(uncaught[0].contains("interrupted"), "{uncaught:?}");
    assert!(
        uncaught[0].contains("https://example.test/hook.js:3:"),
        "{uncaught:?}"
    );
    assert_eq!(rt.execute("'after'").unwrap(), "\"after\"");
}
