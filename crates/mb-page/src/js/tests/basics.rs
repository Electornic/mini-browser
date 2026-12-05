use super::*;

#[test]
fn evaluates_arithmetic() {
    let mut rt = fresh();
    assert_eq!(rt.execute("1 + 2 * 3").unwrap(), "7");
}

#[test]
fn preserves_global_state_between_calls() {
    let mut rt = fresh();
    rt.execute("var page = 41;").unwrap();
    assert_eq!(rt.execute("page + 1").unwrap(), "42");
}

#[test]
fn classic_scripts_run_in_sloppy_mode() {
    // Browsers run classic `<script>`s sloppy. Wikipedia's very first
    // line is `(RLQ=window.RLQ||[]).push(…)` — an implicit global, which
    // forced strict mode turns into "RLQ is not defined".
    let mut rt = fresh();
    rt.execute("implicitGlobal = 5;").unwrap();
    assert_eq!(rt.execute("window.implicitGlobal").unwrap(), "5");
    rt.execute_with_url(
        "(RLQ = window.RLQ || []).push(1);",
        "https://example.com/a.js",
    )
    .unwrap();
    assert_eq!(rt.execute("RLQ.length").unwrap(), "1");
    // `"use strict"` in the source still opts in.
    assert!(rt.execute("'use strict'; undeclared = 1;").is_err());
}

#[test]
fn surfaces_runtime_errors() {
    let mut rt = fresh();
    let err = rt.execute("missing.prop").unwrap_err();
    assert!(
        err.to_lowercase().contains("missing"),
        "error should reference the missing identifier, got: {err}"
    );
}

#[test]
fn execute_with_url_locates_errors() {
    let mut rt = fresh();
    let err = rt
        .execute_with_url("var a = 1;\nmissing.prop", "https://example.com/app.js?v=3")
        .unwrap_err();
    assert_eq!(err.message, "missing is not defined");
    let location = err.location.as_ref().expect("located");
    assert_eq!((location.line, location.col), (2, 1));
    assert_eq!(
        err.summary(),
        "missing is not defined at https://example.com/app.js:2:1"
    );
}

#[test]
fn execute_with_url_names_the_callee_of_a_failed_call() {
    let mut rt = fresh();
    let err = rt
        .execute_with_url("document.nope()", "https://example.com/p#inline-0")
        .unwrap_err();
    assert_eq!(
        err.summary(),
        "not a function (near \"document.nope\") at https://example.com/p#inline-0:1:9"
    );
}

#[test]
fn execute_with_url_returns_bare_error_when_url_is_empty() {
    let mut rt = fresh();
    let err = rt.execute_with_url("missing.prop", "").unwrap_err();
    assert_eq!(err.summary(), "missing is not defined");
}

#[test]
fn evaluates_string_concatenation() {
    let mut rt = fresh();
    assert_eq!(
        rt.execute("'hello, ' + 'world'").unwrap(),
        "\"hello, world\""
    );
}

#[test]
fn drain_pending_jobs_runs_resolved_promise_then() {
    let mut rt = fresh();
    rt.execute("var observed = null; Promise.resolve(7).then(v => { observed = v; });")
        .unwrap();
    // The microtask ran inside execute()'s drain, so the next read
    // observes the assignment.
    assert_eq!(rt.execute("observed").unwrap(), "7");
}

#[test]
fn console_log_does_not_throw() {
    let mut rt = fresh();
    rt.execute("console.log('a', 1, true, null, undefined)")
        .unwrap();
    rt.execute("console.warn('w'); console.error('e')").unwrap();
}

#[test]
fn window_self_globalthis_alias_each_other() {
    let mut rt = fresh();
    assert_eq!(rt.execute("window === globalThis").unwrap(), "true");
    assert_eq!(rt.execute("self === globalThis").unwrap(), "true");
}

#[test]
fn navigator_user_agent_is_browser_identity() {
    let mut rt = fresh();
    assert_eq!(
        rt.execute("navigator.userAgent").unwrap(),
        "\"MiniBrowser/0.1\""
    );
}

#[test]
fn location_accessors_track_set_location_url() {
    let mut rt = fresh();
    assert_eq!(rt.execute("location.href").unwrap(), "\"\"");
    rt.set_location_url("https://example.com:8080/path?q=1#frag");
    assert_eq!(
        rt.execute("location.href").unwrap(),
        "\"https://example.com:8080/path?q=1#frag\""
    );
    assert_eq!(rt.execute("location.protocol").unwrap(), "\"https:\"");
    assert_eq!(rt.execute("location.hostname").unwrap(), "\"example.com\"");
    assert_eq!(rt.execute("location.host").unwrap(), "\"example.com:8080\"");
    assert_eq!(rt.execute("location.pathname").unwrap(), "\"/path\"");
    assert_eq!(rt.execute("location.search").unwrap(), "\"?q=1\"");
    assert_eq!(rt.execute("location.hash").unwrap(), "\"#frag\"");
}

#[test]
fn history_push_then_replace_grows_then_swaps_the_stack() {
    let mut rt = fresh();
    rt.set_location_url("https://example.com/");
    // pushState grows the stack; replaceState swaps the current entry.
    rt.execute("history.pushState({a:1}, '', '/x'); history.replaceState(null, '', '/y')")
        .unwrap();
    assert_eq!(rt.execute("history.length").unwrap(), "2");
    assert_eq!(rt.execute("location.pathname").unwrap(), "\"/y\"");
    assert_eq!(rt.execute("history.state").unwrap(), "null");
}

#[test]
fn window_add_event_listener_is_silent_noop() {
    let mut rt = fresh();
    rt.execute("window.addEventListener('load', () => {}); self.addEventListener('x', null)")
        .unwrap();
}

#[test]
fn queue_microtask_runs_inside_drain() {
    let mut rt = fresh();
    rt.execute("var ran = false; queueMicrotask(() => { ran = true; })")
        .unwrap();
    assert_eq!(rt.execute("ran").unwrap(), "true");
}

#[test]
fn queue_microtask_never_builds_a_page_promise_through_species() {
    // core-js, when it replaces `Promise`, deletes the native
    // prototype's `constructor` and reparents it onto the polyfill's
    // prototype. `then` builds its result via SpeciesConstructor, so a
    // `queueMicrotask` made of `then` constructed a *polyfill* promise
    // per call; resolving it ran the polyfill's notify, which calls
    // `queueMicrotask` again — one microtask forever (compat round 3
    // K4: daum, hani, bbc). A real `queueMicrotask` creates no promise.
    let mut rt = fresh();
    rt.execute(
        "var NativePromise = Promise, constructed = 0, ticks = 0;
             function P(executor) {
                 constructed++;
                 var self = this;
                 executor(function () { notify(self); }, function () {});
             }
             function notify(p) {
                 if (constructed > 1000) return; // keep a regression finite
                 queueMicrotask(function () {});
             }
             Object.defineProperty(P, Symbol.species, { get: function () { return this; } });
             delete NativePromise.prototype.constructor;
             Object.setPrototypeOf(NativePromise.prototype, P.prototype);
             globalThis.Promise = P;
             queueMicrotask(function () { ticks++; });",
    )
    .unwrap();
    assert_eq!(rt.execute("ticks").unwrap(), "1");
    assert_eq!(rt.execute("constructed").unwrap(), "0");
}

#[test]
fn queue_microtask_survives_a_page_replacing_promise() {
    // core-js swaps in its own `Promise` when it distrusts the native
    // one and schedules that polyfill's reactions with
    // `queueMicrotask`. A shim that looked `Promise` up at call time
    // fed the polyfill back into itself until the stack ran out (seen
    // inside core-js on hani, bbc and daum in the compat round 3
    // corpus).
    let mut rt = fresh();
    rt.execute(
        "var ran = false;
             globalThis.Promise = function () {};
             globalThis.Promise.resolve = function () {
                 return { then: function (f) { queueMicrotask(f); } };
             };
             queueMicrotask(function () { ran = true; });",
    )
    .unwrap();
    assert_eq!(rt.execute("ran").unwrap(), "true");
}
