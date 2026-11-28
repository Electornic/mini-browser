//! Compat round 4 step 2 — the small classic-script API surface
//! (docs/compat-round4.md "2단계"). Each API is tested by what a page does
//! with it (the symptom), not by the value a stub would return: pages run
//! through `BrowserState`, scripts and all, and the test reads back what
//! the page's own script made of it.

use std::collections::HashMap;

use mb_runtime::chrome::CHROME_HEIGHT;
use mb_runtime::dom::NodeId;
use mb_runtime::state::BrowserState;
use mb_runtime::{input, render};

const JQUERY_1_9_1: &str = include_str!("fixtures/vendor/jquery-1.9.1.min.js");
const JQUERY_3_7_1: &str = include_str!("fixtures/vendor/jquery-3.7.1.min.js");

fn page_with_scripts(html: &str, scripts: &[(&str, &str)]) -> BrowserState {
    let externals: HashMap<String, String> = scripts
        .iter()
        .map(|(src, body)| (src.to_string(), body.to_string()))
        .collect();
    BrowserState::new(
        "https://example.test/page".into(),
        html.into(),
        String::new(),
        HashMap::new(),
        Vec::new(),
        externals,
        None,
        "",
    )
}

fn page(html: &str) -> BrowserState {
    page_with_scripts(html, &[])
}

fn run(browser: &mut BrowserState, source: &str) -> String {
    browser
        .js
        .execute(source)
        .unwrap_or_else(|e| panic!("{source}: {e}"))
}

fn element_by_id(browser: &BrowserState, id: &str) -> NodeId {
    let document = browser.parsed_document.borrow();
    let mut stack: Vec<NodeId> = document.roots().to_vec();
    while let Some(node) = stack.pop() {
        if document
            .element_data(node)
            .is_some_and(|e| e.attributes.get("id").is_some_and(|v| v == id))
        {
            return node;
        }
        stack.extend(
            document
                .get(node)
                .map(|n| n.children.clone())
                .unwrap_or_default(),
        );
    }
    panic!("no #{id}");
}

fn console_errors(browser: &BrowserState) -> Vec<String> {
    browser
        .js
        .take_console_messages()
        .into_iter()
        .filter(|m| m.level == "error")
        .map(|m| m.text)
        .collect()
}

// ---- 2a: live collections ------------------------------------------------

#[test]
fn live_collection_loop_removing_first_item_terminates() {
    // The classic "empty it" loop: with a static array `c.length` never
    // drops and the loop spins forever (the page's own guard stops it here).
    let mut b = page(
        "<html><body><ul id=list><li class=x>1</li><li class=x>2</li><li class=x>3</li></ul>\
         <p><b>a</b><b>b</b></p>\
         <script>\
           var c = document.getElementsByClassName('x'), n = 0;\
           while (c.length) { c[0].remove(); if (++n > 50) break; }\
           var bs = document.querySelector('p').getElementsByTagName('b'), m = 0;\
           while (bs.length) { bs[0].parentNode.removeChild(bs[0]); if (++m > 50) break; }\
           var result = [n, c.length, m, bs.length, document.querySelectorAll('li, b').length].join(',');\
         </script></body></html>",
    );
    assert_eq!(run(&mut b, "result"), "\"3,0,2,0,0\"");
    assert!(console_errors(&b).is_empty());
}

#[test]
fn get_elements_by_tag_name_is_ascii_case_insensitive_and_supports_star() {
    let mut b = page(
        "<html><body><div id=box><p>one</p><P>two</P><span><p>deep</p></span></div>\
         <script>\
           var box = document.getElementById('box');\
           var ps = document.getElementsByTagName('P');\
           var before = ps.length;\
           var all = box.getElementsByTagName('*');\
           var allBefore = all.length;\
           box.appendChild(document.createElement('p'));\
           var result = [before, ps.length, allBefore, all.length,\
                         all[0].tagName, ps.item(2).textContent, ps.item(99),\
                         box.getElementsByTagName('div').length,\
                         document.getElementsByTagName('*').length > 5].join(',');\
         </script></body></html>",
    );
    // `box` itself isn't in its own `*` collection; the collection sees
    // the appended <p> without being asked again.
    assert_eq!(run(&mut b, "result"), "\"3,4,4,5,P,deep,,0,true\"");
}

#[test]
fn element_get_elements_by_class_name_and_document_get_elements_by_name() {
    let mut b = page(
        "<html><body><form id=f><input name=q value=1><input name=q value=2><input name=r></form>\
         <div id=card class='card big'><i class=card></i><i class='big card'></i></div>\
         <script>\
           var card = document.getElementById('card');\
           var inner = card.getElementsByClassName('big card');\
           var qs = document.getElementsByName('q');\
           var vals = []; qs.forEach(function (el) { vals.push(el.value); });\
           document.getElementById('f').appendChild(document.createElement('input')).setAttribute('name', 'q');\
           var result = [inner.length, qs.length, vals.join('+'), qs instanceof NodeList,\
                         document.getElementsByClassName('card').namedItem('card') === card].join(',');\
         </script></body></html>",
    );
    assert_eq!(run(&mut b, "result"), "\"1,3,1+2,true,true\"");
}

// ---- 2a: manipulation ----------------------------------------------------

#[test]
fn child_node_and_parent_node_methods_place_nodes_like_the_dom() {
    let mut b = page(
        "<html><body><ul id=l><li id=a>a</li><li id=b>b</li></ul>\
         <script>\
           var l = document.getElementById('l'), a = document.getElementById('a'), bb = document.getElementById('b');\
           function li(t) { var e = document.createElement('li'); e.textContent = t; return e; }\
           a.before(li('0'), 'txt');\
           a.after(li('a2'));\
           bb.replaceWith(li('B'), li('C'));\
           l.append(li('end'), 'tail');\
           l.prepend(li('first'));\
           var loose = document.createElement('i'); loose.remove(); loose.before(li('x'));\
           a.remove();\
           var result = l.textContent + '|' + (document.getElementById('a') === null);\
         </script></body></html>",
    );
    assert_eq!(run(&mut b, "result"), "\"first0txta2BCendtail|true\"");
}

#[test]
fn insert_adjacent_html_respects_the_depth_cap_and_does_not_run_scripts() {
    let mut b = page(
        "<html><body><div id=wrap><p id=t>T</p></div>\
         <script>\
           var t = document.getElementById('t');\
           t.insertAdjacentHTML('beforebegin', '<i>1</i>');\
           t.insertAdjacentHTML('AfterBegin', '<i>2</i>');\
           t.insertAdjacentHTML('beforeend', '<i>3</i><script>window.ran = true;<\\/script>');\
           t.insertAdjacentHTML('afterend', '<i>4</i>');\
           var order = document.getElementById('wrap').textContent;\
           var errors = [];\
           try { document.createElement('div').insertAdjacentHTML('afterend', '<b></b>'); }\
           catch (e) { errors.push(e.name); }\
           try { t.insertAdjacentHTML('middle', '<b></b>'); } catch (e) { errors.push(e.name); }\
           var cur = document.body;\
           for (var i = 0; i < 400; i++) { var d = document.createElement('div');\
             try { cur.appendChild(d); cur = d; } catch (e) { break; } }\
           try { cur.insertAdjacentHTML('beforeend', '<b>too deep</b>'); } catch (e) { errors.push(e.message.indexOf('HierarchyRequestError') >= 0 ? 'HierarchyRequestError' : e.message); }\
           var result = [order, typeof window.ran, errors.join('+'), cur.children.length].join(',');\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "result"),
        "\"12T3window.ran = true;4,undefined,NoModificationAllowedError+SyntaxError+HierarchyRequestError,0\""
    );
}

#[test]
fn insert_adjacent_element_and_text_use_the_same_positions() {
    let mut b = page(
        "<html><body><div id=w><span id=s>S</span></div>\
         <script>\
           var s = document.getElementById('s');\
           var moved = document.createElement('em'); moved.textContent = 'E';\
           var r1 = s.insertAdjacentElement('afterend', moved);\
           s.insertAdjacentText('afterbegin', '<');\
           s.insertAdjacentText('beforeend', '>');\
           var r2 = document.createElement('b').insertAdjacentElement('beforebegin', moved);\
           var result = [document.getElementById('w').innerHTML, r1 === moved, r2].join(',');\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "result"),
        "\"<span id=\\\"s\\\">&lt;S&gt;</span><em>E</em>,true,\""
    );
}

// ---- 2a-keep: removed nodes stay alive -------------------------------------

#[test]
fn removed_nodes_can_be_reinserted_and_still_pass_the_tree_checks() {
    // removeChild / remove() / replaceWith / replaceChild / textContent=
    // detach the node and keep it (the DOM's behaviour — jQuery's
    // buildFragment re-inserts nodes it cleared out of a holder). Coming
    // back in, they go through the same cycle and depth checks.
    let mut b = page(
        "<html><body><div id=a><p id=p>para<b>bold</b></p></div><div id=dst></div><ul id=u><li>x</li><li>y</li></ul>\
         <script>\
           var a = document.getElementById('a'), p = document.getElementById('p'), dst = document.getElementById('dst');\
           var kept = a.removeChild(p);\
           var errs = [];\
           dst.appendChild(kept); var moved = dst.textContent;\
           var u = document.getElementById('u'), items = [].slice.call(u.childNodes);\
           u.textContent = '';\
           items.forEach(function (li) { u.appendChild(li); });\
           var bold = p.querySelector('b'); p.remove();\
           try { bold.appendChild(p); } catch (e) { errs.push('cycle:' + (e.message.indexOf('HierarchyRequestError') >= 0)); }\
           var cur = document.body; for (var i = 0; i < 400; i++) { var d = document.createElement('div');\
             try { cur.appendChild(d); cur = d; } catch (e) { break; } }\
           var tall = document.createElement('div'), t = tall; for (var j = 0; j < 5; j++) { var k = document.createElement('div'); t.appendChild(k); t = k; }\
           dst.appendChild(tall); tall.remove();\
           try { cur.parentNode.appendChild(tall); } catch (e) { errs.push('deep:' + (e.message.indexOf('HierarchyRequestError') >= 0)); }\
           var result = [moved, u.textContent, p.textContent, p.parentNode, errs.join('+')].join(',');\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "result"),
        "\"parabold,xy,parabold,,cycle:true+deep:true\""
    );
}

#[test]
fn a_detached_subtree_is_not_painted_or_hit() {
    let mut b = page(
        "<html><head><style>body{margin:0} #kept{position:absolute;left:0;top:0;width:200px;height:50px}</style></head>\
         <body><button id=kept>Kept away</button><p id=out>none</p>\
         <script>\
           var hits = 0, kept = document.getElementById('kept');\
           kept.addEventListener('click', function () { hits++; });\
           kept.remove();\
         </script></body></html>",
    );
    let painted = |b: &mut BrowserState, input: &input::WindowInput| -> bool {
        b.display_list(800, 600, input)
            .iter()
            .any(|c| matches!(c, render::DisplayCommand::Text(t) if t.text.contains("Kept away")))
    };
    let click = input::WindowInput {
        mouse_position: Some((10.0, CHROME_HEIGHT + 10.0)),
        left_mouse_pressed: true,
        ..input::WindowInput::default()
    };
    assert!(!painted(&mut b, &Default::default()));
    assert!(!painted(&mut b, &click));
    assert_eq!(run(&mut b, "hits"), "0");
    // Put back, the same node paints and takes the click again.
    run(&mut b, "document.body.appendChild(kept)");
    assert!(painted(&mut b, &Default::default()));
    let _ = painted(&mut b, &click);
    assert_eq!(run(&mut b, "hits"), "1");
}

#[test]
fn element_attributes_lists_and_writes_through() {
    // What pages do with it: copy `data-*` attributes into a config, and
    // jQuery 1.9.1's support test reads `attributes[name]`.
    let mut b = page(
        "<html><body><div id=w data-size=3 data-mode=dark title=t></div>\
         <script>\
           var w = document.getElementById('w'), cfg = {};\
           for (var i = 0; i < w.attributes.length; i++) {\
             var at = w.attributes[i];\
             if (at.name.indexOf('data-') === 0) cfg[at.name.slice(5)] = at.value;\
           }\
           w.attributes.title.value = 'changed';\
           var names = []; for (var a of w.attributes) names.push(a.name);\
           var result = [JSON.stringify(cfg), w.getAttribute('title'), w.attributes.getNamedItem('nope'),\
                         w.attributes.item(0).ownerElement === w, names.length,\
                         w.attributes instanceof NamedNodeMap].join('|');\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "result"),
        "\"{\\\"mode\\\":\\\"dark\\\",\\\"size\\\":\\\"3\\\"}|changed||true|4|true\""
    );
}

// ---- 2a: traversal ---------------------------------------------------------

#[test]
fn tree_walker_reject_skips_the_subtree_and_skip_only_the_node() {
    let mut b = page(
        "<html><body><div id=root><section class=skip><p>s1</p></section>\
         <section class=reject><p>r1</p></section><p>top</p></div>\
         <script>\
           var root = document.getElementById('root');\
           var w = document.createTreeWalker(root, NodeFilter.SHOW_ELEMENT, function (n) {\
             if (n.className === 'reject') return NodeFilter.FILTER_REJECT;\
             if (n.className === 'skip') return NodeFilter.FILTER_SKIP;\
             return NodeFilter.FILTER_ACCEPT; });\
           var seen = [], n;\
           while ((n = w.nextNode())) seen.push(n.tagName + ':' + n.textContent);\
           var back = []; while ((n = w.previousNode())) back.push(n.textContent);\
           var texts = [], tw = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);\
           while ((n = tw.nextNode())) if (n.data.trim()) texts.push(n.data);\
           var top = document.createTreeWalker(document, NodeFilter.SHOW_ELEMENT);\
           var result = [seen.join(' '), back.join(' '), texts.length, top.nextNode().tagName,\
                         w.currentNode === root].join('|');\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "result"),
        "\"P:s1 P:top|s1 s1r1top|4|HTML|true\""
    );
}

#[test]
fn node_iterator_walks_tree_order_and_back() {
    let mut b = page(
        "<html><body><ol id=o><li>1<b>x</b></li><li>2</li></ol>\
         <script>\
           var it = document.createNodeIterator(document.getElementById('o'), NodeFilter.SHOW_ELEMENT,\
             { acceptNode: function (n) { return n.tagName === 'B' ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT; } });\
           var fwd = [], n; while ((n = it.nextNode())) fwd.push(n.tagName);\
           var rev = []; while ((n = it.previousNode())) rev.push(n.tagName);\
           var result = fwd.join(',') + '|' + rev.join(',') + '|' + it.pointerBeforeReferenceNode;\
         </script></body></html>",
    );
    // REJECT is SKIP for a NodeIterator: the <b> is left out, its siblings aren't.
    assert_eq!(run(&mut b, "result"), "\"OL,LI,LI|LI,LI,OL|true\"");
}

// ---- 2a: events ------------------------------------------------------------

#[test]
fn dispatch_event_reaches_listeners() {
    let mut b = page(
        "<html><body><div id=outer><button id=btn>go</button></div><div id=gone></div>\
         <script>\
           var log = [], btn = document.getElementById('btn'), outer = document.getElementById('outer');\
           btn.addEventListener('ping', function (e) { log.push('btn:' + e.eventPhase + ':' + (e.currentTarget === btn)); });\
           outer.addEventListener('ping', function (e) { log.push('outer:' + e.eventPhase + ':' + (e.target === btn)); });\
           document.addEventListener('ping', function () { log.push('doc'); });\
           window.addEventListener('ping', function () { log.push('win'); });\
           var r1 = btn.dispatchEvent(new CustomEvent('ping', { bubbles: true, cancelable: true, detail: 7 }));\
           log.push('|');\
           btn.dispatchEvent(new Event('ping'));\
           log.push('|');\
           outer.addEventListener('stop', function (e) { log.push('outer-stop'); });\
           btn.addEventListener('stop', function (e) { e.stopPropagation(); e.preventDefault(); log.push('btn-stop'); });\
           var r2 = btn.dispatchEvent(new MouseEvent('stop', { bubbles: true, cancelable: true, clientX: 3 }));\
           var bus = new EventTarget(), got = null;\
           bus.addEventListener('msg', function (e) { got = e.type + e.detail; });\
           bus.dispatchEvent(new CustomEvent('msg', { detail: '!' }));\
           btn.addEventListener('boom', function () { throw new Error('listener broke'); });\
           var r3 = btn.dispatchEvent(new Event('boom'));\
           var result = [log.join(' '), r1, r2, got, r3].join(',');\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "result"),
        "\"btn:2:true outer:3:true doc win | btn:2:true | btn-stop,true,false,msg!,true\""
    );
    let errors = console_errors(&b);
    assert!(
        errors.len() == 1 && errors[0].contains("listener broke"),
        "{errors:?}"
    );
}

// ---- 2a-cap: the capture phase ---------------------------------------------

#[test]
fn capture_listeners_run_before_target_and_bubble() {
    let mut b = page(
        "<html><body><div id=outer><button id=btn>go</button></div>\
         <script>\
           var log = [], btn = document.getElementById('btn'), outer = document.getElementById('outer');\
           function on(t, name, capture) { t.addEventListener('ping', function (e) {\
             log.push(name + (capture ? '^' : '') + e.eventPhase); }, capture); }\
           on(window, 'win', true); on(window, 'win', false);\
           on(document, 'doc', true); on(document, 'doc', false);\
           on(outer, 'outer', false); on(outer, 'outer', true);\
           on(btn, 'btn', false); on(btn, 'btn', true);\
           btn.dispatchEvent(new Event('ping', { bubbles: true }));\
           var full = log.join(' '); log = [];\
           btn.dispatchEvent(new Event('ping'));\
           var noBubble = log.join(' '); log = [];\
           document.addEventListener('ping', function (e) { e.stopPropagation(); log.push('stop'); }, { capture: true });\
           btn.dispatchEvent(new Event('ping', { bubbles: true }));\
           var stopped = log.join(' ');\
           var result = [full, noBubble, stopped].join('|');\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "result"),
        "\"win^1 doc^1 outer^1 btn^2 btn2 outer3 doc3 win3|win^1 doc^1 outer^1 btn^2 btn2|win^1 doc^1 stop\""
    );
}

#[test]
fn remove_event_listener_pairs_on_the_capture_flag_and_options_are_read() {
    let mut b = page(
        "<html><body><p id=p>x</p>\
         <script>\
           var p = document.getElementById('p'), n = { cap: 0, bub: 0, once: 0, obj: 0 }, passiveRead = false;\
           function cap() { n.cap++; } function bub() { n.bub++; }\
           p.addEventListener('e', cap, true);\
           p.addEventListener('e', cap, { capture: true });\
           p.addEventListener('e', bub);\
           p.removeEventListener('e', cap);\
           p.dispatchEvent(new Event('e'));\
           p.removeEventListener('e', cap, { capture: true });\
           p.dispatchEvent(new Event('e'));\
           p.addEventListener('e', function () { n.once++; }, { once: true,\
             get passive() { passiveRead = true; return true; } });\
           p.addEventListener('e', { handleEvent: function (ev) { n.obj += (this.tag === 'h' && ev.type === 'e') ? 1 : 0; }, tag: 'h' });\
           p.dispatchEvent(new Event('e')); p.dispatchEvent(new Event('e'));\
           var result = JSON.stringify(n) + '|' + passiveRead;\
         </script></body></html>",
    );
    // The capture listener (registered once — dedup on the flag) survives a
    // removal without the flag; `once` fires once; a handleEvent object works.
    assert_eq!(
        run(&mut b, "result"),
        "\"{\\\"cap\\\":1,\\\"bub\\\":4,\\\"once\\\":1,\\\"obj\\\":2}|true\""
    );
}

#[test]
fn engine_focus_and_click_reach_capture_listeners_on_ancestors() {
    // focus doesn't bubble, but `document.addEventListener('focus', f,
    // true)` — how pages watch focus — sees it in the capture phase.
    let mut b = page(
        "<html><body><form id=f><input id=q></form>\
         <script>\
           var log = [];\
           document.addEventListener('focus', function (e) { log.push('cap:' + e.target.id + e.eventPhase); }, true);\
           document.addEventListener('focus', function () { log.push('bubble-doc'); });\
           document.getElementById('f').addEventListener('click', function (e) {\
             log.push('form^' + e.eventPhase); }, true);\
         </script></body></html>",
    );
    let q = element_by_id(&b, "q");
    b.js.dispatch_event_at(q, "focus");
    b.js.dispatch_event(q, "click");
    assert_eq!(run(&mut b, "log.join(' ')"), "\"cap:q1 form^1\"");
}

#[test]
fn create_event_needs_init_event_before_dispatch() {
    let mut b = page(
        "<html><body><p id=p></p>\
         <script>\
           var p = document.getElementById('p'), seen = [], errs = [];\
           p.addEventListener('legacy', function (e) { seen.push(e.type + ':' + e.bubbles + ':' + (e instanceof Event)); });\
           document.addEventListener('legacy', function () { seen.push('doc'); });\
           var e = document.createEvent('HTMLEvents');\
           try { p.dispatchEvent(e); } catch (err) { errs.push(err.name); }\
           e.initEvent('legacy', true, true);\
           p.dispatchEvent(e);\
           var c = document.createEvent('CustomEvent');\
           c.initCustomEvent('legacy', false, false, { n: 1 });\
           p.dispatchEvent(c);\
           try { document.createEvent('NoSuchEvent'); } catch (err) { errs.push(err.name); }\
           var result = seen.join(' ') + '|' + errs.join(',') + '|' + c.detail.n;\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "result"),
        "\"legacy:true:true doc legacy:false:true|InvalidStateError,NotSupportedError|1\""
    );
}

#[test]
fn engine_events_reach_document_and_window_listeners() {
    // A connected element's event path ends at document and window, so a
    // page's "click anywhere" / keyboard-shortcut listeners see input.
    let mut b = page(
        "<html><body><button id=btn>go</button>\
         <script>\
           var log = [];\
           document.addEventListener('click', function (e) { log.push('doc:' + e.target.id); });\
           window.addEventListener('click', function () { log.push('win'); });\
           window.addEventListener('DOMContentLoaded', function (e) { log.push('ready:' + (e.target === document)); });\
         </script></body></html>",
    );
    assert_eq!(run(&mut b, "log.join(' ')"), "\"ready:true\"");
    let btn = element_by_id(&b, "btn");
    b.js.dispatch_event(btn, "click");
    assert_eq!(run(&mut b, "log.join(' ')"), "\"ready:true doc:btn win\"");
    // A detached node's path stops at its own root.
    run(
        &mut b,
        "var loose = document.createElement('i'); loose.dispatchEvent(new Event('click', { bubbles: true }));",
    );
    assert_eq!(run(&mut b, "log.join(' ')"), "\"ready:true doc:btn win\"");
}

#[test]
fn current_script_is_set_while_a_script_runs() {
    let mut b = page_with_scripts(
        "<html><body><div id=slot></div>\
         <script id=first>var firstId = document.currentScript && document.currentScript.id;</script>\
         <script id=ext src=\"app.js\" data-config=\"cfg-7\"></script>\
         <script>var scripts = document.getElementsByTagName('script');\
           var lastIsMe = scripts[scripts.length - 1] === document.currentScript;\
           var later = 'unset'; setTimeout(function () { later = document.currentScript; }, 0);</script>\
         </body></html>",
        &[(
            "app.js",
            "var extConfig = document.currentScript.getAttribute('data-config');",
        )],
    );
    assert_eq!(
        run(
            &mut b,
            "[firstId, extConfig, lastIsMe, later, document.currentScript].join(',')"
        ),
        "\"first,cfg-7,true,,\""
    );
}

// ---- 2a: geometry and documents ------------------------------------------

#[test]
fn get_client_rects_is_empty_without_a_box() {
    let mut b = page(
        "<html><body><div id=v style='width:50px;height:20px'>v</div><div id=h style='display:none'>h</div>\
         <script>function vis(id) { return document.getElementById(id).getClientRects().length > 0; }</script>\
         </body></html>",
    );
    // Rects come from the last layout (the one-frame lag): none yet.
    assert_eq!(
        run(&mut b, "[vis('v'), vis('h')].join()"),
        "\"false,false\""
    );
    let _ = b.display_list(800, 600, &Default::default());
    assert_eq!(run(&mut b, "[vis('v'), vis('h')].join()"), "\"true,false\"");
    assert_eq!(
        run(
            &mut b,
            "var r = document.getElementById('v').getClientRects().item(0); [r.width, r.height].join()"
        ),
        "\"50,20\""
    );
}

#[test]
fn create_html_document_builds_detached_nodes_the_page_can_adopt() {
    let mut b = page(
        "<html><body><div id=target></div>\
         <script>\
           var d = document.implementation.createHTMLDocument('t');\
           d.body.innerHTML = '<form></form><form></form><img src=x onerror=\"window.fired=1\">';\
           var count = d.body.childNodes.length;\
           var base = d.createElement('base'); d.head.appendChild(base);\
           document.getElementById('target').appendChild(d.body.firstChild);\
           var result = [count, d.title === undefined ? d.head.textContent : d.title,\
                         d.nodeType, document.querySelectorAll('#target form').length,\
                         d.documentElement.tagName, typeof window.fired].join(',');\
         </script></body></html>",
    );
    assert_eq!(run(&mut b, "result"), "\"3,t,9,1,HTML,undefined\"");
}

// ---- 2a: jQuery (MIT originals, unmodified) -------------------------------

fn jquery_page(jquery: &str) -> BrowserState {
    page_with_scripts(
        "<html><body><ul id=list><li class=item>one</li><li class=item>two</li></ul><div id=box></div>\
         <script src=\"jquery.js\"></script>\
         <script>\
           var ready = false; $(function () { ready = true; });\
           var clicks = 0; $('#list').on('click', 'li', function () { clicks++; });\
           $('<p class=\"made\">made</p>').appendTo('#box');\
           $('.item').addClass('seen').last().after('<li class=item>three</li>');\
           var result = [$.fn.jquery, $('.item').length, $('#list li:first').text(),\
                         $('#box').find('p.made').length, $('li.seen').length,\
                         $('#list').children().eq(2).text()].join(',');\
         </script></body></html>",
        &[("jquery.js", jquery)],
    )
}

#[test]
fn jquery_1_9_1_initialises_and_selects() {
    let mut b = jquery_page(JQUERY_1_9_1);
    assert_eq!(console_errors(&b), Vec::<String>::new());
    assert_eq!(run(&mut b, "result"), "\"1.9.1,3,one,1,2,three\"");
    assert_eq!(run(&mut b, "ready"), "true");
}

#[test]
fn jquery_3_7_1_initialises_and_selects() {
    let mut b = jquery_page(JQUERY_3_7_1);
    assert_eq!(console_errors(&b), Vec::<String>::new());
    assert_eq!(run(&mut b, "result"), "\"3.7.1,3,one,1,2,three\"");
    assert_eq!(run(&mut b, "ready"), "true");
}
