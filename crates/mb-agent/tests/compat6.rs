// Compat round 6 ⑤ (docs/compat-round6.md 0단계 G, D9): the twelve
// behaviour checks, frozen as code at step 0 — each is the design table's
// "끝 상태 단언" for its item, on a hand-written fixture (patterns only, no
// real-site content). Every test is `#[ignore]`d with the step that should
// make it pass; that step only removes the `#[ignore]` (and doesn't touch
// the assertions). `#[ignore]` tests don't count in the test baseline.

use std::collections::HashMap;

use mb_agent::{AgentBrowser, AgentConfig, Observation, ObserveOptions, Role, Scope};
use mb_page::dom::NodeId;
use mb_page::net::Url;

fn page(html: &str) -> (AgentBrowser, Observation) {
    let mut b = AgentBrowser::new(AgentConfig::default());
    b.state_mut().current_url = Some(Url::parse("http://localhost:8000/compat6").unwrap());
    b.state_mut()
        .install_document(html.into(), String::new(), HashMap::new());
    let observation = whole(&mut b);
    (b, observation)
}

fn whole(b: &mut AgentBrowser) -> Observation {
    // `js()` runs outside the frame loop: settle first so the view is
    // rebuilt from the changed tree, as after any page script.
    b.settle();
    b.observe(&ObserveOptions {
        scope: Scope::Full,
        ..ObserveOptions::default()
    })
}

/// Run `source` in the page; its completion value as the runtime shows it
/// (`"x"` for a string, `true`, `3`).
fn js(b: &mut AgentBrowser, source: &str) -> String {
    b.state_mut().js.execute(source).unwrap()
}

fn find(observation: &Observation, role: Role, name: &str) -> NodeId {
    observation
        .elements
        .iter()
        .find(|e| e.role == role && e.name == name)
        .unwrap_or_else(|| panic!("no {role:?} {name:?} in\n{}", observation.to_text()))
        .id
}

fn page_text(observation: &Observation) -> String {
    observation.to_text()
}

#[test]
fn compat6_1_inner_html_keeps_a_comment() {
    let (mut b, _) = page("<div id=d></div>");
    js(
        &mut b,
        "var d = document.getElementById('d'); d.innerHTML = 'a<!--x-->b';",
    );
    assert_eq!(js(&mut b, "d.childNodes.length"), "3");
    assert_eq!(js(&mut b, "d.childNodes[1].nodeType"), "8");
    assert_eq!(js(&mut b, "d.childNodes[1].data"), "\"x\"");
    assert_eq!(js(&mut b, "d.innerHTML"), "\"a<!--x-->b\"");
    let after = whole(&mut b);
    assert!(page_text(&after).contains("ab"), "{}", page_text(&after));
}

#[test]
fn compat6_2_create_comment_leaves_the_element_empty() {
    let (mut b, _) = page("<style>#e:empty { color: rgb(1, 2, 3); }</style><p id=e></p>");
    js(
        &mut b,
        "var e = document.getElementById('e'); e.appendChild(document.createComment(''));",
    );
    assert_eq!(js(&mut b, "e.firstChild instanceof Comment"), "true");
    assert_eq!(js(&mut b, "e.matches('#e:empty')"), "true");
    assert_eq!(js(&mut b, "getComputedStyle(e).color"), "\"rgb(1, 2, 3)\"");
    assert_eq!(js(&mut b, "e.childNodes.length"), "1");
}

#[test]
#[ignore = "round 6 step 1b"]
fn compat6_3_template_content_parses_in_template_context() {
    let (mut b, _) = page("<table id=t><tbody></tbody></table>");
    js(
        &mut b,
        "var t = document.createElement('template');\
         t.innerHTML = '<tr><td><button>x</button></td></tr>';\
         document.getElementById('t').tBodies[0].appendChild(t.content.cloneNode(true));",
    );
    assert_eq!(js(&mut b, "t.childNodes.length"), "0");
    assert_eq!(js(&mut b, "t.content.firstChild.localName"), "\"tr\"");
    assert_eq!(
        js(&mut b, "t.innerHTML"),
        "\"<tr><td><button>x</button></td></tr>\""
    );
    let after = whole(&mut b);
    let button = find(&after, Role::Button, "x");
    b.click(button).expect("the appended button takes a click");
}

#[test]
#[ignore = "round 6 step 1b"]
fn compat6_4_node_accessors_work_on_a_fragment() {
    let (mut b, _) = page("<div id=d></div>");
    js(
        &mut b,
        "var f = document.createDocumentFragment();\
         var a = document.createElement('i'); f.appendChild(a); f.appendChild(document.createElement('b'));\
         var first = Object.getOwnPropertyDescriptor(Node.prototype, 'firstChild').get.call(f);",
    );
    assert_eq!(js(&mut b, "first === a"), "true");
    js(&mut b, "document.getElementById('d').appendChild(f);");
    assert_eq!(js(&mut b, "f.childNodes.length"), "0");
    assert_eq!(
        js(&mut b, "document.getElementById('d').childNodes.length"),
        "2"
    );
    assert_eq!(js(&mut b, "a.parentNode.id"), "\"d\"");
}

#[test]
#[ignore = "round 6 step 1b"]
fn compat6_5_import_node_and_a_tree_walker_over_a_fragment() {
    let (mut b, _) = page("<div></div>");
    js(
        &mut b,
        "var t = document.createElement('template'); t.innerHTML = '<!--?--><p>x</p>';\
         var copy = document.importNode(t.content, true);\
         var walker = document.createTreeWalker(document, 133);\
         walker.currentNode = copy;\
         var seen = [];\
         for (var n = walker.nextNode(); n; n = walker.nextNode()) seen.push(n.nodeType);",
    );
    assert_eq!(
        js(&mut b, "copy !== t.content && copy.nodeType === 11"),
        "true"
    );
    assert_eq!(
        js(&mut b, "copy.firstChild !== t.content.firstChild"),
        "true"
    );
    assert_eq!(
        js(&mut b, "seen.indexOf(8) >= 0 && seen.indexOf(1) >= 0"),
        "true"
    );
}

#[test]
#[ignore = "round 6 step 1c"]
fn compat6_6_vue2_style_checks_and_clearing_inline_hidden() {
    let (mut b, before) =
        page("<div id=v style=\"visibility: hidden\"><button>Shown later</button></div>");
    assert!(!before.elements.iter().any(|e| e.name == "Shown later"));
    assert_eq!(
        js(
            &mut b,
            "var v = document.getElementById('v'); 'visibility' in v.style"
        ),
        "true"
    );
    assert_eq!(js(&mut b, "'--x' in v.style"), "false");
    js(&mut b, "v.style.visibility = '';");
    let after = whole(&mut b);
    find(&after, Role::Button, "Shown later");
}

#[test]
#[ignore = "round 6 step 1c"]
fn compat6_7_referrer_compat_mode_and_inner_width() {
    let (mut b, _) = page("<!doctype html><p>x</p>");
    assert_eq!(js(&mut b, "document.referrer"), "\"\"");
    assert_eq!(js(&mut b, "document.compatMode"), "\"CSS1Compat\"");
    let width = b.config().viewport_width;
    assert_eq!(js(&mut b, "innerWidth"), width.to_string());
}

#[test]
#[ignore = "round 6 step 2a"]
fn compat6_8_character_data_observer_runs_before_the_next_timer() {
    // core-js's Promise: a text node's `characterData` observer schedules
    // the callback (a microtask), so it runs before any timer.
    let (mut b, _) = page("<p>x</p>");
    js(
        &mut b,
        "var calls = []; var n = document.createTextNode('');\
         new MutationObserver(function () { calls.push('mo'); }).observe(n, { characterData: true });\
         setTimeout(function () { calls.push('timer'); }, 0);\
         n.data = '1';",
    );
    b.settle();
    assert_eq!(js(&mut b, "calls.join(',')"), "\"mo,timer\"");
}

#[test]
#[ignore = "round 6 step 2a"]
fn compat6_9_child_list_records_and_a_self_feeding_observer_stops() {
    let (mut b, _) = page("<div id=root></div>");
    js(
        &mut b,
        "var root = document.getElementById('root'); var log = []; var batches = 0; var removed = null;\
         new MutationObserver(function (records) {\
           batches++;\
           records.forEach(function (r) {\
             log.push(r.type + ':' + r.addedNodes.length + ':' + r.removedNodes.length);\
             if (r.removedNodes.length) removed = r.removedNodes[0];\
           });\
         }).observe(root, { childList: true, subtree: true });\
         var a = document.createElement('p'); root.appendChild(a);\
         a.appendChild(document.createElement('span'));\
         root.innerHTML = '';",
    );
    b.settle();
    assert_eq!(
        js(&mut b, "log.join(' ')"),
        "\"childList:1:0 childList:1:0 childList:0:1\""
    );
    assert_eq!(js(&mut b, "removed === a"), "true");
    assert_eq!(js(&mut b, "batches"), "1");
    // An observer that changes its own target every time: the delivery
    // cap (D11) stops it with one console line, and the frame ends.
    js(
        &mut b,
        "var t = document.createElement('div'); var k = 0;\
         new MutationObserver(function () { t.setAttribute('n', String(++k)); })\
           .observe(t, { attributes: true });\
         t.setAttribute('n', '0');",
    );
    b.settle();
    let lines: Vec<String> = b
        .state()
        .js
        .take_console_messages()
        .into_iter()
        .map(|m| m.text)
        .filter(|t| t.contains("MutationObserver"))
        .collect();
    assert_eq!(lines.len(), 1, "{lines:?}");
}

#[test]
#[ignore = "round 6 step 3c"]
fn compat6_10_counters_name_links_and_list_markers_show() {
    let (_, observation) = page(
        "<style>ol { counter-reset: n; } li { counter-increment: n; } a::before { content: counter(n); }\
         ul.nav { list-style: none; }</style>\
         <ol><li><a href=#one></a></li><li><a href=#two></a></li><li><a href=#three></a></li></ol>\
         <ul class=nav><li>Alpha</li><li>Beta</li></ul>",
    );
    for name in ["1", "2", "3"] {
        find(&observation, Role::Link, name);
    }
    let text = page_text(&observation);
    for marker in ["1.", "2.", "3."] {
        assert!(text.contains(marker), "{marker} in\n{text}");
    }
    assert!(
        !text.contains("• Alpha") && !text.contains("•Alpha"),
        "{text}"
    );
}

#[test]
#[ignore = "round 6 step 4a"]
fn compat6_11_declarative_shadow_root_and_a_slotted_button() {
    let (mut b, observation) = page(
        "<div id=host><template shadowrootmode=open><button>Inner</button><slot></slot></template>\
         <button>Light</button></div>",
    );
    let inner = find(&observation, Role::Button, "Inner");
    let light = find(&observation, Role::Button, "Light");
    b.click(inner).expect("the shadow button takes a click");
    b.click(light).expect("the slotted button takes a click");
    assert_eq!(
        js(
            &mut b,
            "document.getElementById('host').shadowRoot !== null"
        ),
        "true"
    );
    assert_eq!(
        js(
            &mut b,
            "document.getElementById('host').querySelector('template') === null"
        ),
        "true"
    );
}

#[test]
#[ignore = "round 6 step 4b"]
fn compat6_12_events_from_a_shadow_button_are_retargeted() {
    let (mut b, _) = page("<div id=host></div>");
    js(
        &mut b,
        "var host = document.getElementById('host'); var root = host.attachShadow({ mode: 'open' });\
         var btn = document.createElement('button'); btn.textContent = 'Shadow'; root.appendChild(btn);\
         var target = null, first = null;\
         host.addEventListener('click', function (e) { target = e.target; first = e.composedPath()[0]; });",
    );
    let after = whole(&mut b);
    let button = find(&after, Role::Button, "Shadow");
    b.click(button).unwrap();
    assert_eq!(js(&mut b, "target === host"), "true");
    assert_eq!(js(&mut b, "first === btn"), "true");
}
