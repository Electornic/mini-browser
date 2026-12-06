// compat round 4 step 0 P4: the script-error rules on hand-written console
// lines (the shapes `console.txt` holds), against the frozen list file.
// Round 5 step 0 P4: the `r5` rows and the property-read kind.

#[allow(dead_code)] // shared with examples/compat_probe.rs, which uses the rest
#[path = "../examples/compat_support/classify.rs"]
mod classify;

use classify::{ApiList, ErrorKind, classify_lines, kind_of, message_of};

fn list() -> ApiList {
    ApiList::parse(include_str!("../../../scripts/compat-js-apis.tsv"))
}

fn round4_list() -> ApiList {
    ApiList::parse_round4(include_str!("../../../scripts/compat-js-apis.tsv"))
}

fn round6_list() -> ApiList {
    ApiList::parse_round6(include_str!("../../../scripts/compat-js-apis.tsv"))
}

#[test]
fn round_6_rows_are_read_only_by_the_round_6_list() {
    // Round 6 step 0 P4: `createComment` (naver, daum) is a missing-api
    // in the round-6 columns only — the round-5 columns stay frozen.
    let message = "TypeError: not a function (near \"document.createComment\")";
    assert_eq!(
        kind_of(message, &round6_list(), false),
        ErrorKind::MissingApi("createComment".into())
    );
    assert_eq!(kind_of(message, &list(), false), ErrorKind::PageBug);
    assert_eq!(kind_of(message, &round4_list(), false), ErrorKind::PageBug);
    let read = "TypeError: cannot read property 'postMessage' of undefined (near \"frame.contentWindow.postMessage\")";
    assert_eq!(
        kind_of(read, &round6_list(), false),
        ErrorKind::MissingApi("contentWindow".into())
    );
    assert!(round6_list().len() > list().len());
}

#[test]
fn readable_stream_not_defined_is_a_missing_api_in_round_5() {
    // Round 4's list didn't have it: `js-classify.tsv` called velog's first
    // error a page bug. The frozen columns keep that verdict.
    let message = "ReferenceError: ReadableStream is not defined";
    assert_eq!(
        kind_of(message, &list(), false),
        ErrorKind::MissingApi("ReadableStream".into())
    );
    assert_eq!(kind_of(message, &round4_list(), false), ErrorKind::PageBug);
}

#[test]
fn failed_read_of_a_listed_property_is_a_missing_api() {
    // quickjs-ng's wording names the property read (`replace`); the
    // `near` excerpt names the member that was undefined (`platform`).
    let list = list();
    for near in [
        "navigator.platform.replace",
        "getNavigator().platform.replace",
        "window.navigator.platform.toLowerCase",
    ] {
        let message = format!("cannot read property 'replace' of undefined (near \"{near}\")");
        assert_eq!(
            kind_of(&message, &list, false),
            ErrorKind::MissingApi("platform".into()),
            "{near}"
        );
    }
    assert_eq!(
        kind_of(
            "TypeError: cannot read property 'nav' of undefined (near \"PAGE_VAR.BODY.dataset.nav\")",
            &list,
            false
        ),
        ErrorKind::MissingApi("dataset".into())
    );
    // Off the list, too short to name a member, no excerpt, round 4's
    // list: page bugs.
    for message in [
        "cannot read property 'replace' of undefined (near \"config.mode.replace\")",
        "cannot read property 'replace' of undefined (near \"platform.replace\")",
        "cannot read property 'replace' of undefined",
    ] {
        assert_eq!(
            kind_of(message, &list, false),
            ErrorKind::PageBug,
            "{message}"
        );
    }
    assert_eq!(
        kind_of(
            "cannot read property 'replace' of undefined (near \"navigator.platform.replace\")",
            &round4_list(),
            false
        ),
        ErrorKind::PageBug
    );
}

#[test]
fn first_blocker_names_the_first_lines_kind_and_api() {
    let list = list();
    let verdict = classify_lines(
        &[
            "Uncaught in script: cannot read property 'replace' of undefined (near \"navigator.platform.replace\") at https://a.test/sdk.js:1:9",
            "Uncaught in script: ReferenceError: ReadableStream is not defined at https://a.test/app.js:1:1",
        ],
        &list,
    );
    assert_eq!(verdict.first_blocker(), "missing-api:platform");
    assert_eq!(verdict.any_missing_api, vec!["platform", "ReadableStream"]);
    let bug = classify_lines(
        &["Uncaught in script: x.y is not a function at https://a.test/a.js:1:1"],
        &list,
    );
    assert_eq!(bug.first_blocker(), "page-bug");
    assert_eq!(classify_lines(&[], &list).first_blocker(), "");
}

#[test]
fn list_file_parses_with_apis_and_cascades() {
    let list = list();
    assert!(list.len() > 50, "{}", list.len());
    assert_eq!(
        kind_of("jQuery is not defined", &list, true),
        ErrorKind::Cascade("jQuery".into())
    );
}

#[test]
fn missing_api_from_not_a_function_and_not_defined() {
    let list = list();
    let lines = [
        "Uncaught in script: not a function (near \"d.getElementsByTagName\") at https://cdn.test/jquery-1.9.1.min.js:3:10388",
        "Uncaught in script: ReferenceError: customElements is not defined at https://a.test/#inline-2:1:5",
        "Uncaught in timer callback: TypeError: not a function (near \"window.matchMedia\") at https://a.test/app.js:9:1",
    ];
    let verdict = classify_lines(&lines, &list);
    assert_eq!(
        verdict.first_missing_api.as_deref(),
        Some("getElementsByTagName")
    );
    assert_eq!(
        verdict.first_error.as_deref(),
        Some("not a function (near \"d.getElementsByTagName\")")
    );
    assert_eq!(
        verdict.any_missing_api,
        ["getElementsByTagName", "customElements", "matchMedia"]
    );
    assert_eq!(verdict.kinds(), "missing-api:3,page-bug:0,cascade:0");
}

#[test]
fn library_not_defined_after_a_missing_api_is_a_cascade() {
    let list = list();
    let lines = [
        "Uncaught in script: not a function (near \"d.getElementsByTagName\") at https://cdn.test/jq.js:3:1",
        "Uncaught in script: $ is not defined at https://a.test/#inline-0:1:301",
        "Uncaught in timer callback: ReferenceError: jQuery is not defined at https://a.test/x.js:1:2",
    ];
    let verdict = classify_lines(&lines, &list);
    assert_eq!(verdict.kinds(), "missing-api:1,page-bug:0,cascade:2");
    // Without an earlier missing-api the same line is a page bug.
    let verdict = classify_lines(&lines[1..], &list);
    assert_eq!(verdict.kinds(), "missing-api:0,page-bug:2,cascade:0");
    assert_eq!(verdict.first_missing_api, None);
}

#[test]
fn of_undefined_and_unknown_callees_are_page_bugs() {
    let list = list();
    let lines = [
        "Uncaught in script: TypeError: cannot read property 'match' of undefined at https://w.test/load.php:1:20",
        "Uncaught in script: not a function (near \"e.join\") at https://d.test/s.js:2:3",
    ];
    let verdict = classify_lines(&lines, &list);
    assert_eq!(verdict.kinds(), "missing-api:0,page-bug:2,cascade:0");
    assert_eq!(
        verdict.first_error.as_deref(),
        Some("TypeError: cannot read property 'match' of undefined")
    );
    assert!(verdict.first_missing_api.is_none());
}

#[test]
fn repeated_lines_count_once_and_other_levels_are_ignored() {
    let list = list();
    let same = "Uncaught in script: TypeError: cannot read property 'src' of null at https://b.test/t.js:1:9";
    let lines = [same, "console error from the page", same, same];
    let verdict = classify_lines(&lines, &list);
    assert_eq!(verdict.uncaught_dedup, 1);
    assert_eq!(verdict.page_bug, 1);
    // Same message, another place: a separate line.
    let elsewhere = same.replace(":1:9", ":7:9");
    let verdict = classify_lines(&[same, &elsewhere], &list);
    assert_eq!(verdict.uncaught_dedup, 2);
}

#[test]
fn message_strips_the_context_and_the_location_only() {
    assert_eq!(
        message_of("Uncaught in listener: Error: failed at step 2 at https://a.test/x.js:1:2"),
        "Error: failed at step 2"
    );
    assert_eq!(message_of("Uncaught in script: boom"), "boom");
}
