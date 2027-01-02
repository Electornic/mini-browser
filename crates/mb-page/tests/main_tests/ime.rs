use super::*;

// ---- compat round 5 step 1e: IME (D8) ----

/// A search form: `#q` (text), `#pw` (password), a submit button, and
/// every keyboard / composition / input event on `#q` / `#pw` logged as
/// `type[:data]`, plus `submits`.
const IME_PAGE: &str = concat!(
    r#"<form id="f"><input id="q" name="q"><input id="pw" type="password">"#,
    r#"<button id="go">Go</button></form>"#,
    "<script>var log = []; var submits = 0; ['q','pw'].forEach(function (id) {",
    "var el = document.getElementById(id);",
    "el.addEventListener('keydown', function (e) { log.push('keydown:' + e.key + ':' + e.keyCode + ':' + e.isComposing); });",
    "['compositionstart','compositionupdate','compositionend'].forEach(function (t) {",
    "el.addEventListener(t, function (e) { log.push(t + ':' + e.data); }); });",
    "['beforeinput','input'].forEach(function (t) {",
    "el.addEventListener(t, function (e) { log.push(t + ':' + (e.data == null ? '' : e.data) + ':' + e.isComposing); }); });",
    "}); document.getElementById('f').addEventListener('submit', function (e) { submits++; e.preventDefault(); });",
    "function take() { var out = log.join(' '); log = []; return out; }</script>"
);

fn ime_page() -> BrowserState {
    let mut b = act_page(IME_PAGE);
    act_focus(&mut b, "q");
    b
}

fn ime_frame(b: &mut BrowserState, ime: Vec<input::ImeEvent>, enter: bool) {
    act_key(
        b,
        input::WindowInput {
            ime,
            enter_pressed: enter,
            ..input::WindowInput::default()
        },
    );
}

fn q_value(b: &mut BrowserState) -> String {
    act_js(b, "document.getElementById('q').value")
        .trim_matches('"')
        .to_string()
}

#[test]
fn ime_preedit_enters_value_with_composition_events() {
    let mut b = ime_page();
    take_log(&mut b);
    ime_frame(&mut b, vec![pre("ㅇ")], false);
    assert_eq!(q_value(&mut b), "ㅇ", "the composing text is in the value");
    assert_eq!(
        take_log(&mut b),
        "keydown:Process:229:false compositionstart: compositionupdate:ㅇ \
             beforeinput:ㅇ:true input:ㅇ:true"
    );
    ime_frame(&mut b, vec![pre("아")], false);
    assert_eq!(q_value(&mut b), "아", "replaced, not appended");
    assert_eq!(
        take_log(&mut b),
        "keydown:Process:229:true compositionupdate:아 beforeinput:아:true input:아:true"
    );
}

#[test]
fn ime_commit_and_preedit_in_one_frame_are_both_applied() {
    // Korean: the key after "안" commits it and starts "ㄴ" — one frame.
    let mut b = ime_page();
    ime_frame(&mut b, vec![pre("안")], false);
    take_log(&mut b);
    ime_frame(&mut b, vec![commit("안"), pre("ㄴ")], false);
    assert_eq!(q_value(&mut b), "안ㄴ");
    assert_eq!(
        take_log(&mut b),
        "keydown:Process:229:true beforeinput:안:true input:안:true compositionend:안 \
             compositionstart: compositionupdate:ㄴ beforeinput:ㄴ:true input:ㄴ:true"
    );
}

#[test]
fn one_keydown_229_per_ime_batch() {
    let mut b = ime_page();
    take_log(&mut b);
    ime_frame(&mut b, vec![pre("ㅎ"), pre("하"), pre("한")], false);
    let log = take_log(&mut b);
    assert_eq!(log.matches("keydown:").count(), 1, "{log}");
    // An empty preedit alone (nothing composing) is no key at all.
    ime_frame(&mut b, vec![commit("한"), pre("")], false);
    take_log(&mut b);
    ime_frame(&mut b, vec![pre("")], false);
    assert_eq!(take_log(&mut b), "");
}

#[test]
fn ime_commit_ends_composition() {
    let mut b = ime_page();
    for frame in [
        vec![pre("ㅇ")],
        vec![pre("아")],
        vec![pre("안")],
        vec![commit("안"), pre("ㄴ")],
        vec![pre("녀")],
        vec![pre("녕")],
        vec![commit("녕")],
    ] {
        ime_frame(&mut b, frame, false);
    }
    assert_eq!(q_value(&mut b), "안녕");
    let log = take_log(&mut b);
    assert!(log.ends_with("input:녕:true compositionend:녕"), "{log}");
    // A typed character after it is plain typing again.
    act_key(
        &mut b,
        input::WindowInput {
            typed: "!".into(),
            ..input::WindowInput::default()
        },
    );
    assert_eq!(q_value(&mut b), "안녕!");
}

#[test]
fn ime_consumed_enter_does_not_submit() {
    // An Enter that arrives while a composition is still open belongs
    // to the input method: it ends the composition, no submit.
    let mut b = ime_page();
    ime_frame(&mut b, vec![pre("한")], true);
    assert_eq!(act_js(&mut b, "submits"), "0");
    assert_eq!(q_value(&mut b), "한");
    assert!(take_log(&mut b).ends_with("compositionend:한"));
}

#[test]
fn enter_after_commit_submits_once() {
    // Korean IMEs commit, then hand the Enter on: one submit.
    let mut b = ime_page();
    ime_frame(&mut b, vec![pre("한")], false);
    ime_frame(&mut b, vec![commit("한")], true);
    frame(&mut b);
    assert_eq!(act_js(&mut b, "submits"), "1");
    assert_eq!(q_value(&mut b), "한");
}

#[test]
fn ime_is_disabled_in_password_field() {
    let mut b = ime_page();
    let request = b.ime_request();
    assert!(request.allowed, "a text field asks for the IME");
    assert!(request.cursor.is_some(), "with a caret to place it by");
    act_focus(&mut b, "pw");
    assert!(!b.ime_request().allowed, "a password field turns it off");
    // And if one arrives anyway, nothing composes into the password.
    ime_frame(&mut b, vec![pre("ㅎ"), commit("한")], false);
    assert_eq!(
        act_js(&mut b, "document.getElementById('pw').value"),
        "\"\""
    );
    // The address bar asks for it too; nothing focused doesn't.
    b.address_bar_focused = true;
    assert!(b.ime_request().allowed);
    b.address_bar_focused = false;
    let _ = b.display_list(
        800,
        600,
        &input::WindowInput {
            escape_pressed: true,
            ..input::WindowInput::default()
        },
    );
    assert!(!b.ime_request().allowed);
}

#[test]
fn address_bar_composes_without_events() {
    let mut b = ime_page();
    b.address_bar_focused = true;
    b.address_bar_selected = true;
    ime_frame(&mut b, vec![pre("ㄴ")], false);
    assert_eq!(b.address_input, "ㄴ", "the selection is replaced");
    ime_frame(&mut b, vec![pre("나")], false);
    ime_frame(&mut b, vec![commit("나"), pre("ㅁ")], false);
    assert_eq!(b.address_input, "나ㅁ");
    let before = b.address_input.clone();
    // Enter while composing belongs to the IME: no navigation.
    ime_frame(&mut b, vec![pre("무")], true);
    assert_eq!(b.address_input, "나무");
    assert!(b.address_bar_focused, "{before}");
}

// ---- compat round 5: idle frames stay idle (1e window check, freeze) ----

#[test]
fn idle_frames_with_a_resting_pointer_reuse_the_view() {
    // A page with every round-5 path armed — a scrolled container, a
    // focused text field (IME request every frame), a resting person's
    // pointer over a box with pointer listeners — must not rebuild the
    // view or ask for continuous redraws once it is quiet.
    let mut b = scr_page(concat!(
        r#"<input id="q"><details><summary>More</summary><p>Body</p></details>"#,
        "<script>var moves = 0; document.getElementById('outer').addEventListener(",
        "'mousemove', function () { moves++; });</script>"
    ));
    act_js(&mut b, "document.getElementById('outer').scrollTop = 40");
    act_focus(&mut b, "q");
    let at = ptr_point(&mut b, "outer");
    for _ in 0..3 {
        ptr_frame(&mut b, Some(at), false, false, false);
    }
    let view = b.current_view().unwrap();
    let revision = b.parsed_document.borrow().revision();
    let moves = act_js(&mut b, "moves");
    for _ in 0..20 {
        ptr_frame(&mut b, Some(at), false, false, false);
        let _ = b.ime_request();
    }
    assert!(
        std::rc::Rc::ptr_eq(&view, &b.current_view().unwrap()),
        "idle frames reuse the view"
    );
    assert_eq!(b.parsed_document.borrow().revision(), revision);
    assert_eq!(act_js(&mut b, "moves"), moves, "no move events at rest");
    assert!(!b.wants_continuous_redraw(), "nothing asks for frames");
}

#[test]
fn a_composition_is_no_longer_than_its_field() {
    let mut b = ime_page();
    act_js(
        &mut b,
        "document.getElementById('q').setAttribute('maxlength', 2)",
    );
    ime_frame(&mut b, vec![pre("안")], false);
    ime_frame(&mut b, vec![commit("안"), pre("ㄴ")], false);
    ime_frame(&mut b, vec![pre("녕")], false);
    assert_eq!(q_value(&mut b), "안녕");
    ime_frame(&mut b, vec![commit("녕"), pre("하")], false);
    assert_eq!(q_value(&mut b), "안녕");
    ime_frame(&mut b, vec![commit("하")], false);
    assert_eq!(q_value(&mut b), "안녕");
    act_js(
        &mut b,
        "document.getElementById('q').setAttribute('readonly', '')",
    );
    ime_frame(&mut b, vec![pre("세"), commit("세")], false);
    assert_eq!(q_value(&mut b), "안녕");
}
