//! Compat round 4 step 2 — the small classic-script API surface
//! (docs/compat-round4.md "2단계"). Each API is tested by what a page does
//! with it (the symptom), not by the value a stub would return: pages run
//! through `BrowserState`, scripts and all, and the test reads back what
//! the page's own script made of it.

use std::collections::HashMap;

use mb_page::chrome::CHROME_HEIGHT;
use mb_page::dom::NodeId;
use mb_page::state::BrowserState;
use mb_page::{input, net, render};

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
        Some(net::Url::parse(PAGE_URL).unwrap()),
        "",
    )
}

const PAGE_URL: &str = "https://www.example.test/docs/page.html";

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
fn document_images_is_the_live_same_object_img_collection() {
    let mut b = page(
        "<html><body><img id=a src=x.png><div><IMG name=logo></div><picture><img id=c></picture>\
         <svg><image href=y.png></image></svg>\
         <script>\
           var imgs = document.images;\
           var before = imgs.length;\
           document.body.appendChild(document.createElement('img')).id = 'late';\
           document.getElementById('a').remove();\
           var result = [typeof document.images, before, imgs.length,\
                         imgs === document.images, imgs instanceof HTMLCollection,\
                         imgs[0].name, imgs.logo === imgs[0], imgs.namedItem('late') === imgs[2],\
                         imgs.item(9), imgs[0] instanceof HTMLImageElement,\
                         Array.from(imgs).map(function (i) { return i.id || i.name; }).join('+')].join(',');\
         </script></body></html>",
    );
    // The `<svg><image>` isn't an `<img>`; the appended `<img>` shows up and
    // the removed one drops out without asking again.
    assert_eq!(
        run(&mut b, "result"),
        "\"object,3,3,true,true,logo,true,true,,true,logo+c+late\""
    );
    // A `createHTMLDocument()` document has its own (empty) collection,
    // built without the page-replaceable `getElementsByTagName`.
    assert_eq!(
        run(
            &mut b,
            "var d = document.implementation.createHTMLDocument('t'); \
             var orig = Element.prototype.getElementsByTagName; \
             Element.prototype.getElementsByTagName = function () { return []; }; \
             var n = d.images.length; Element.prototype.getElementsByTagName = orig; \
             d.body.appendChild(d.createElement('img')); \
             [n, d.images.length, d.images === d.images, d.images instanceof HTMLCollection, \
              document.images.length].join()"
        ),
        "\"0,1,true,true,3\""
    );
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
fn display_contents_element_has_empty_client_rects() {
    // Compat round 4 3a: a `display: contents` element has no box — empty
    // `getClientRects`, a zero `getBoundingClientRect` — while its lifted
    // child has its own rect (Chrome).
    let mut b = page(
        "<html><body><div id=c style='display:contents;padding:20px'><div id=k style='width:50px;height:20px'>k</div></div>\
         <script>function rects(id) { var e = document.getElementById(id); var r = e.getBoundingClientRect();\
           return [e.getClientRects().length, r.width, r.height, e.offsetWidth].join(); }</script>\
         </body></html>",
    );
    let _ = b.display_list(800, 600, &Default::default());
    assert_eq!(run(&mut b, "rects('c')"), "\"0,0,0,0\"");
    assert_eq!(run(&mut b, "rects('k')"), "\"1,50,20,50\"");
}

#[test]
fn display_contents_ancestor_gets_hover_from_its_child() {
    // Compat round 4 3a: the hover path is a DOM path, so the box-less
    // `contents` element is hovered when its lifted child is, and its
    // `:hover` colour reaches the child's text by inheritance.
    let mut b = page(
        "<html><head><style>body{margin:0} .c{display:contents} .c:hover{color:rgb(255,0,0)}\
         .k{display:block;width:100px;height:30px}</style></head>\
         <body><a class=c href='/x'><span class=k>Lifted</span></a></body></html>",
    );
    let over = input::WindowInput {
        mouse_position: Some((10.0, CHROME_HEIGHT + 10.0)),
        ..input::WindowInput::default()
    };
    let red = |commands: &[render::DisplayCommand]| {
        commands.iter().any(|c| {
            matches!(c, render::DisplayCommand::Text(t)
                if t.text.contains("Lifted") && t.color.r == 255 && t.color.g == 0)
        })
    };
    assert!(!red(&b.display_list(800, 600, &Default::default())));
    let _ = b.display_list(800, 600, &over);
    assert!(red(&b.display_list(800, 600, &over)));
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

// ---- 2b: platform objects ------------------------------------------------

fn frame(b: &mut BrowserState, width: usize, page_height: usize) {
    let _ = b.display_list(
        width,
        page_height + CHROME_HEIGHT as usize,
        &Default::default(),
    );
}

fn painted_text(b: &mut BrowserState, width: usize, needle: &str) -> bool {
    b.display_list(width, 600 + CHROME_HEIGHT as usize, &Default::default())
        .iter()
        .any(|c| matches!(c, render::DisplayCommand::Text(t) if t.text.contains(needle)))
}

#[test]
fn match_media_uses_the_same_evaluator_as_the_cascade() {
    // The script's answer and the cascade's `@media` block agree on the
    // same page area — before the first frame too (the embedder's viewport).
    let html = "<html><head><style>.wide-only{display:none} @media (min-width: 900px) and (orientation: landscape) { .wide-only{display:block} }</style></head>\
         <body><p class=wide-only>WIDE LAYOUT</p>\
         <script>var q = matchMedia('(min-width: 900px) and (orientation: landscape)');\
           var atLoad = q.matches; var media = q.media; var bad = matchMedia('min-width: 900px').media;</script></body></html>";
    let mut b = page(html);
    b.set_viewport(800, 600);
    b.install_document(html.into(), String::new(), HashMap::new());
    assert_eq!(
        run(&mut b, "[atLoad, media, bad].join('|')"),
        "\"false|(min-width: 900px) and (orientation: landscape)|not all\""
    );
    assert!(!painted_text(&mut b, 800, "WIDE LAYOUT"));
    assert!(painted_text(&mut b, 1000, "WIDE LAYOUT"));
    assert_eq!(run(&mut b, "q.matches"), "true");
}

#[test]
fn match_media_change_fires_only_when_the_result_flips() {
    let mut b = page(
        "<html><body><script>\
           var log = [], q = matchMedia('(min-width: 900px)');\
           q.addEventListener('change', function (e) { log.push('ev:' + e.matches + ':' + e.media); });\
           q.addListener(function (e) { log.push('legacy:' + e.matches); });\
           q.onchange = function (e) { log.push('on:' + (e instanceof MediaQueryListEvent)); };\
           var unwatched = matchMedia('(min-width: 900px)');\
         </script></body></html>",
    );
    // Scripts ran at the default 1280-wide page area (true); the embedder's
    // 800 flips it once — one call per listener (three kinds).
    b.set_viewport(800, 600);
    frame(&mut b, 800, 600);
    assert_eq!(run(&mut b, "log.length"), "3");
    run(&mut b, "log = []");
    frame(&mut b, 1000, 600);
    frame(&mut b, 1100, 600);
    frame(&mut b, 1100, 500);
    assert_eq!(
        run(&mut b, "log.join(' ')"),
        "\"ev:true:(min-width: 900px) legacy:true on:true\""
    );
    frame(&mut b, 700, 600);
    assert_eq!(run(&mut b, "log.length"), "6");
}

#[test]
fn document_cookie_lives_for_the_session_and_reads_like_a_browser() {
    // enwiki / kowiki's first script does `document.cookie.match(…)`; the
    // jar outlives the document (D8 b) but never reaches HTTP.
    let html = "<html><body><script>\
           var before = document.cookie;\
           document.cookie = 'skin=vector; path=/';\
           document.cookie = 'seen=1';\
           document.cookie = 'tok=x; HttpOnly';\
           var m = document.cookie.match(/(?:^|; )skin=([^;]*)/);\
         </script></body></html>";
    let mut b = page(html);
    assert_eq!(
        run(&mut b, "[before, m && m[1], document.cookie].join('|')"),
        "\"|vector|seen=1; skin=vector\""
    );
    b.install_document(
        "<html><body><script>var again = document.cookie;</script></body></html>".into(),
        String::new(),
        HashMap::new(),
    );
    assert_eq!(run(&mut b, "again"), "\"seen=1; skin=vector\"");
}

#[test]
fn url_search_params_write_back_to_href() {
    let mut b = page(
        "<html><body><script>\
           var u = new URL('list?page=2&q=a+b#top', location.href);\
           var p = u.searchParams;\
           var read = [u.href, u.origin, u.pathname, p.get('q'), p.get('page')].join(' ');\
           p.set('page', '3'); p.append('tag', 'x y&z'); p.delete('q');\
           var written = u.href;\
           u.search = '?only=1';\
           var back = [p.get('only'), p.has('page'), String(new URLSearchParams({a: '1', b: '2'})),\
                       [...new URLSearchParams([['k', 'v']]).keys()].join()].join(' ');\
           var errors = []; try { new URL('no scheme'); } catch (e) { errors.push(e.name); }\
           var result = [read, written, back, errors.join(), URL.canParse('https://x.test/')].join(' | ');\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "result"),
        "\"https://www.example.test/docs/list?page=2&q=a+b#top https://www.example.test /docs/list a b 2 | \
         https://www.example.test/docs/list?page=3&tag=x+y%26z#top | 1 false a=1&b=2 k | TypeError | true\""
    );
}

/// RUSTSEC-2026-0592: `url` ≤ 2.5.8 took a `blob:` URL's origin by calling
/// itself on the inner URL, so a page's `new URL("blob:".repeat(N) + …)`
/// recursed N deep — 10,000 overflows a 2 MiB thread stack (an abort, not
/// a panic). 2.5.9 follows the URL Standard: only an `http`/`https`/`file`
/// inner URL lends its origin, anything else (`blob:` included) is opaque.
#[test]
fn nested_blob_url_origin_is_opaque_and_does_not_recurse() {
    let mut b = page(
        "<html><body><script>\
           var deep = new URL('blob:'.repeat(10000) + 'https://a.test/');\
           var result = [new URL('blob:https://a.test/x').origin,\
                         new URL('blob:blob:https://a.test/x').origin,\
                         deep.origin, deep.protocol].join(' ');\
         </script></body></html>",
    );
    assert_eq!(run(&mut b, "result"), "\"https://a.test null null blob:\"");
}

#[test]
fn text_decoder_rejects_unknown_labels() {
    let mut b = page(
        "<html><body><script>\
           var bytes = new TextEncoder().encode('한글 ✓ 😀');\
           var round = new TextDecoder('UTF8').decode(bytes);\
           var bom = new TextDecoder().decode(new Uint8Array([0xEF, 0xBB, 0xBF, 0x41]));\
           var bad = new TextDecoder().decode(new Uint8Array([0x41, 0xC3, 0x28, 0xFF]));\
           var errs = [];\
           try { new TextDecoder('no-such-encoding'); } catch (e) { errs.push(e.name); }\
           try { new TextDecoder('utf-8', { fatal: true }).decode(new Uint8Array([0xFF])); } catch (e) { errs.push(e.name); }\
           var result = [bytes.length, round, bom, bad, errs.join()].join('|');\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "result"),
        "\"15|한글 ✓ 😀|A|A\u{fffd}(\u{fffd}|RangeError,TypeError\""
    );
}

#[test]
fn structured_clone_survives_a_page_replacing_map() {
    let mut b = page(
        "<html><body><script>\
           var RealMap = Map; window.Map = function () { throw new Error('page Map'); };\
           var src = { d: new Date(5), m: new RealMap([['k', [1, 2]]]), s: new Set(['x']),\
                       re: /a+/gi, buf: new Uint8Array([1, 2, 3]), err: new TypeError('boom') };\
           src.self = src;\
           var c = structuredClone(src);\
           var errs = [];\
           try { structuredClone({ f: function () {} }); } catch (e) { errs.push(e.name); }\
           try { structuredClone(document.body); } catch (e) { errs.push(e.name); }\
           var result = [c !== src, c.self === c, c.d.getTime(), c.m instanceof RealMap, c.m.get('k')[1],\
                         c.s.has('x'), c.re.flags, c.buf[2], c.buf.buffer !== src.buf.buffer,\
                         c.err instanceof TypeError, c.err.message, errs.join()].join(',');\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "result"),
        "\"true,true,5,true,2,true,gi,3,true,true,boom,DataCloneError,DataCloneError\""
    );
}

#[test]
fn screen_is_the_page_area() {
    let mut b = page("<html><body><script>var s0 = screen.width;</script></body></html>");
    b.set_viewport(800, 600);
    assert_eq!(
        run(
            &mut b,
            "[s0, screen.width, screen.height, screen.availWidth, screen.colorDepth, screen.orientation.type].join()"
        ),
        "\"1280,800,600,800,24,landscape-primary\""
    );
}

#[test]
fn intersection_observer_reports_an_element_scrolled_into_view() {
    // The lazy-loading pattern (yna): fill an item once it comes into view.
    let mut b = page(
        "<html><head><style>body{margin:0} .spacer{height:2000px} #lazy{height:100px}</style></head>\
         <body><div class=spacer></div><div id=lazy>placeholder</div>\
         <script>\
           var seen = [];\
           var io = new IntersectionObserver(function (entries) {\
             entries.forEach(function (e) {\
               seen.push(e.isIntersecting + ':' + e.intersectionRatio);\
               if (e.isIntersecting) { e.target.textContent = 'LOADED ITEM'; io.unobserve(e.target); }\
             });\
           }, { threshold: [0, 0.5] });\
           io.observe(document.getElementById('lazy'));\
         </script></body></html>",
    );
    b.set_viewport(800, 600);
    frame(&mut b, 800, 600);
    frame(&mut b, 800, 600);
    assert_eq!(run(&mut b, "seen.join(' ')"), "\"false:0\"");
    b.scroll_offset = 1500.0;
    frame(&mut b, 800, 600);
    frame(&mut b, 800, 600);
    assert_eq!(run(&mut b, "seen.join(' ')"), "\"false:0 true:1\"");
    assert_eq!(
        run(&mut b, "document.getElementById('lazy').textContent"),
        "\"LOADED ITEM\""
    );
}

#[test]
fn websocket_stub_errors_then_closes() {
    // daum keeps `this.ws` and calls its EventTarget methods; the stub
    // never connects: error, then close 1006, on the engine timer queue.
    let mut b = page(
        "<html><body><script>\
           var log = [];\
           var ws = new WebSocket('wss://push.example.test/socket');\
           log.push('state:' + ws.readyState);\
           function onErr() { log.push('error'); }\
           ws.addEventListener('error', onErr);\
           ws.onclose = function (e) { log.push('close:' + e.code + ':' + e.wasClean + ':' + ws.readyState); };\
           var errs = []; try { ws.send('x'); } catch (e) { errs.push(e.name); }\
           try { new WebSocket('ftp://x.test/'); } catch (e) { errs.push(e.name); }\
         </script></body></html>",
    );
    frame(&mut b, 800, 600);
    run(&mut b, "ws.removeEventListener('error', onErr)");
    assert_eq!(
        run(
            &mut b,
            "[log.join(' '), errs.join(), ws instanceof EventTarget, WebSocket.CLOSED].join('|')"
        ),
        "\"state:0 error close:1006:false:3|InvalidStateError,SyntaxError|true|3\""
    );
}

#[test]
fn get_computed_style_lets_a_page_branch_on_the_cascade() {
    // A page that decides what to do from computed values: the menu toggle
    // labels itself from `display`, a layout switch reads an `@media`-driven
    // value, and a read right after a class change sees the change (forced
    // recalc, as in Chrome).
    let html = "<html><head><style>\
           .menu { display: none; color: #ff0000; padding-left: 10px; }\
           .menu.open { display: flex; }\
           @media (min-width: 900px) { .layout { float: left; } }\
         </style></head><body>\
         <button id=t>?</button><div class=menu id=m style='opacity: 0.5'>items</div>\
         <div class=layout id=l>x</div><span id=s>s</span>\
         <script>\
           var m = document.getElementById('m'), cs = getComputedStyle(m);\
           document.getElementById('t').textContent = cs.display === 'none' ? 'Open menu' : 'Close menu';\
           var before = cs.display;\
           m.classList.add('open');\
           var after = cs.display;\
           var floated = getComputedStyle(document.getElementById('l')).cssFloat;\
           var result = [before, after, cs.getPropertyValue('color'), cs.opacity, cs.paddingLeft,\
             getComputedStyle(document.getElementById('s')).display, cs.position, floated,\
             getComputedStyle(document.createElement('div')).display === '',\
             getComputedStyle(m, '::before').display === '', cs.length > 10, typeof cs.item(0)].join('|');\
           var errs = []; try { cs.setProperty('color', 'blue'); } catch (e) { errs.push(e.name); }\
         </script></body></html>";
    let mut b = page(html);
    b.set_viewport(800, 600);
    b.install_document(html.into(), String::new(), HashMap::new());
    assert_eq!(
        run(&mut b, "result + '|' + errs.join()"),
        "\"none|flex|rgb(255, 0, 0)|0.5|10px|inline|static|none|true|true|true|string|NoModificationAllowedError\""
    );
    assert!(painted_text(&mut b, 800, "Open menu"));
    // The box size is the used one, from the last layout.
    run(&mut b, "m.style.width = '200px'");
    frame(&mut b, 800, 600);
    frame(&mut b, 800, 600);
    assert_eq!(run(&mut b, "getComputedStyle(m).width"), "\"200px\"");
}

#[test]
fn get_computed_style_overflow_serialises_both_axes() {
    // Compat round 4 step 5a: `overflow` is a shorthand over the computed
    // axes — one keyword when they agree, else `x y`; `visible` next to
    // `hidden` computes to `auto`.
    let mut b = page(
        "<html><head><style>#a { overflow: hidden } #b { overflow: hidden visible }</style></head>\
         <body><div id=a>a</div><div id=b>b</div><div id=c>c</div><script>\
           var o = function (id) { return getComputedStyle(document.getElementById(id)).overflow; };\
           var result = [o('a'), o('b'), o('c'), getComputedStyle(document.getElementById('b')).overflowY].join('|');\
         </script></body></html>",
    );
    assert_eq!(run(&mut b, "result"), "\"hidden|hidden auto|visible|auto\"");
}

#[test]
fn navigator_languages_matches_navigator_language() {
    // example.com picks its text with `navigator.languages.some(…)`.
    let mut b = page(
        "<html><body><p lang=en>hello</p><p lang=ko>안녕</p><script>\
           var P = [...document.querySelectorAll('p')], p;\
           navigator.languages.some(function (l) { return p = P.find(function (x) { return x.lang == l.split('-')[0]; }); });\
           var langs = navigator.languages; langs.push && (function () { try { langs.push('x'); } catch (e) {} })();\
           var result = [navigator.language, navigator.languages.join(), Object.isFrozen(navigator.languages), p.textContent].join('|');\
         </script></body></html>",
    );
    assert_eq!(run(&mut b, "result"), "\"en-US|en-US,en|true|hello\"");
}

// ---- 2b (layer 3): AbortController, crypto ---------------------------------

#[test]
fn abort_controller_cancels_listeners_fetches_and_times_out() {
    // google's pattern: one controller tears down a component's listeners
    // and requests; a timeout signal bounds a wait.
    let mut b = page(
        "<html><body><button id=b>b</button><script>\
           var log = [], ctl = new AbortController(), btn = document.getElementById('b');\
           btn.addEventListener('ping', function () { log.push('ping'); }, { signal: ctl.signal });\
           ctl.signal.addEventListener('abort', function (e) { log.push('abort:' + ctl.signal.reason.name); });\
           btn.dispatchEvent(new Event('ping'));\
           ctl.abort(); ctl.abort();\
           btn.dispatchEvent(new Event('ping'));\
           btn.addEventListener('ping', function () { log.push('late'); }, { signal: ctl.signal });\
           btn.dispatchEvent(new Event('ping'));\
           fetch('data.json', { signal: ctl.signal }).then(function () { log.push('fetched'); },\
             function (e) { log.push('fetch:' + e.name); });\
           var thrown = ''; try { ctl.signal.throwIfAborted(); } catch (e) { thrown = e.name; }\
           var pre = AbortSignal.abort('why');\
           var t = AbortSignal.timeout(0);\
           t.onabort = function () { log.push('timeout:' + t.reason.name); };\
           var anyOf = AbortSignal.any([new AbortController().signal, pre]);\
           var result = [ctl.signal.aborted, thrown, pre.reason, anyOf.aborted, anyOf.reason,\
                         ctl.signal instanceof EventTarget].join(',');\
         </script></body></html>",
    );
    frame(&mut b, 800, 600);
    assert_eq!(
        run(&mut b, "result + '|' + log.join(' ')"),
        "\"true,AbortError,why,true,why,true|ping abort:AbortError fetch:AbortError timeout:TimeoutError\""
    );
}

#[test]
fn crypto_random_values_come_from_the_os_not_the_agent_seed() {
    // Security decision (2b): PKCE verifiers, nonces and CSRF tokens a page
    // makes with `crypto` must not be predictable from the agent's fixed
    // seed — two runtimes with the same seed draw different bytes.
    let html = "<html><body><script>\
           var id = crypto.randomUUID();\
           var bytes = Array.from(crypto.getRandomValues(new Uint8Array(32))).join('.');\
           var errs = [];\
           try { crypto.getRandomValues(new Uint8Array(65537)); } catch (e) { errs.push(e.name); }\
           try { crypto.getRandomValues(new Float32Array(2)); } catch (e) { errs.push(e.name); }\
           var big = crypto.getRandomValues(new Uint32Array(16384)).length;\
           var shape = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(id);\
           var mathBefore = Math.random();\
         </script></body></html>";
    let seeded = |seed: u32| -> (String, String) {
        let mut b = page(html);
        b.set_js_options(mb_page::js::JsOptions {
            fixed_clock: None,
            random_seed: Some(seed),
        });
        (
            run(
                &mut b,
                "[shape, errs.join(), big, typeof crypto.subtle].join('|')",
            ),
            run(&mut b, "[id, bytes, mathBefore].join('|')"),
        )
    };
    let (checks, first) = seeded(7);
    assert_eq!(
        checks,
        "\"true|QuotaExceededError,TypeMismatchError|16384|undefined\""
    );
    let (_, second) = seeded(7);
    // The seed still fixes Math.random (replay), but not crypto.
    let math = |s: &str| s.trim_matches('"').rsplit('|').next().unwrap().to_string();
    assert_eq!(math(&first), math(&second));
    let crypto_part = |s: &str| s.rsplit_once('|').unwrap().0.to_string();
    assert_ne!(crypto_part(&first), crypto_part(&second));
}

// ---- 2c: customElements -----------------------------------------------------

#[test]
fn custom_element_defined_after_parse_is_upgraded_before_define_returns() {
    // yna / daum: the markup has the tags, a later script defines them and
    // the element renders itself — in document order, before define returns.
    let mut b = page(
        "<html><body><site-header id=h1></site-header><main><site-header id=h2></site-header></main>\
         <script>\
           var order = [], before = document.getElementById('h1');\
           class SiteHeader extends HTMLElement {\
             constructor() { super(); order.push('ctor:' + this.id); }\
             connectedCallback() { order.push('connected:' + this.id); this.innerHTML = '<a href=\"/\">Home</a>'; }\
           }\
           customElements.define('site-header', SiteHeader);\
           order.push('define returned');\
           var result = [order.join(' '), before instanceof SiteHeader, before === document.getElementById('h1'),\
                         customElements.get('site-header') === SiteHeader,\
                         customElements.getName(SiteHeader), document.querySelectorAll('site-header a').length,\
                         typeof HTMLElement.prototype.attachShadow].join('|');\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "result"),
        // `attachShadow` exists since compat round 6 (minimal, unrendered).
        "\"ctor:h1 connected:h1 ctor:h2 connected:h2 define returned|true|true|true|site-header|2|function\""
    );
    assert!(painted_text(&mut b, 800, "Home"));
}

#[test]
fn upgrade_fires_attribute_changed_then_connected() {
    let mut b = page(
        "<html><body><x-badge kind=new other=1></x-badge>\
         <script>\
           var log = [];\
           class XBadge extends HTMLElement {\
             static get observedAttributes() { return ['kind', 'size']; }\
             attributeChangedCallback(n, o, v) { log.push('attr:' + n + ':' + o + '>' + v); }\
             connectedCallback() { log.push('connected'); }\
             disconnectedCallback() { log.push('disconnected'); }\
           }\
           customElements.define('x-badge', XBadge);\
           var el = document.querySelector('x-badge');\
           el.setAttribute('size', 'l'); el.setAttribute('other', '2'); el.removeAttribute('kind');\
           el.toggleAttribute('size');\
           el.remove();\
           document.body.appendChild(el);\
           var result = log.join(' ');\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "result"),
        "\"attr:kind:null>new connected attr:size:null>l attr:kind:new>null attr:size:l>null disconnected connected\""
    );
}

#[test]
fn create_element_runs_the_constructor_synchronously() {
    let mut b = page(
        "<html><body><div id=host></div><script>\
           var log = [];\
           class XCard extends HTMLElement {\
             constructor() { super(); this.ready = true; log.push('ctor'); }\
             connectedCallback() { log.push('connected:' + this.isConnected); }\
           }\
           customElements.define('x-card', XCard);\
           var a = document.createElement('X-CARD');\
           log.push('created:' + a.ready + ':' + (a instanceof XCard) + ':' + a.tagName);\
           var c = new XCard();\
           document.getElementById('host').append(a, c);\
           var whenLog = [];\
           customElements.whenDefined('x-later').then(function (k) { whenLog.push(k.name); });\
           customElements.define('x-later', class XLater extends HTMLElement {});\
           log.push('loc:' + (document.location === window.location) + ':' + document.location.pathname);\
           var errs = [];\
           try { customElements.define('x-card', class extends HTMLElement {}); } catch (e) { errs.push(e.name); }\
           try { customElements.define('nodash', class extends HTMLElement {}); } catch (e) { errs.push(e.name); }\
           try { new HTMLElement(); } catch (e) { errs.push(e.name); }\
         </script></body></html>",
    );
    assert_eq!(
        run(
            &mut b,
            "[log.join(' '), whenLog.join(), errs.join()].join('|')"
        ),
        "\"ctor created:true:true:X-CARD ctor connected:true connected:true loc:true:/docs/page.html|XLater|NotSupportedError,SyntaxError,TypeError\""
    );
}

#[test]
fn custom_element_constructor_throwing_does_not_stop_the_page() {
    let mut b = page(
        "<html><body><x-broken></x-broken><x-fine></x-fine><script>\
           customElements.define('x-broken', class extends HTMLElement {\
             constructor() { super(); throw new Error('broken widget'); } });\
           customElements.define('x-fine', class extends HTMLElement {\
             connectedCallback() { this.textContent = 'FINE WIDGET'; } });\
           var made = document.createElement('x-broken');\
           var after = 'page continued:' + made.tagName;\
         </script></body></html>",
    );
    assert_eq!(run(&mut b, "after"), "\"page continued:X-BROKEN\"");
    let errors = console_errors(&b);
    assert!(
        errors.len() == 2 && errors.iter().all(|e| e.contains("broken widget")),
        "{errors:?}"
    );
    assert!(painted_text(&mut b, 800, "FINE WIDGET"));
}

#[test]
fn custom_elements_inserted_by_inner_html_upgrade_when_connected() {
    // A component tree the app builds after defining: innerHTML into a
    // connected container upgrades; into a detached one waits for
    // insertion; `upgrade()` does it on demand.
    let mut b = page(
        "<html><body><div id=app></div><script>\
           var log = [];\
           customElements.define('x-item', class extends HTMLElement {\
             constructor() { super(); log.push('ctor'); }\
             connectedCallback() { log.push('in'); } disconnectedCallback() { log.push('out'); } });\
           document.getElementById('app').innerHTML = '<x-item></x-item>';\
           var box = document.createElement('div'); box.innerHTML = '<x-item></x-item>';\
           log.push('|');\
           document.body.appendChild(box);\
           log.push('|');\
           var loose = document.createElement('div'); loose.innerHTML = '<x-item></x-item>';\
           customElements.upgrade(loose);\
           log.push('|');\
           document.getElementById('app').innerHTML = '';\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "log.join(' ')"),
        "\"ctor in | ctor in | ctor | out\""
    );
}

// ---- compat round 4 step 4a′: popover and dialog methods ----------------

#[test]
fn show_popover_matches_popover_open() {
    // The showing state is what `:popover-open` and the UA rule read: the
    // popover's computed display flips, `beforetoggle` can cancel opening,
    // and `toggle` follows in a later task.
    let html = r#"<html><body><div id="p" popover><a href="/x">Tip</a></div><div id="plain">x</div><p id="log"></p>
           <script>
             var log = [];
             var p = document.getElementById('p');
             p.addEventListener('beforetoggle', function (e) {
               log.push('before ' + e.oldState + '>' + e.newState);
               if (window.veto) e.preventDefault();
             });
             p.addEventListener('toggle', function (e) { log.push('toggle ' + e.newState); });
           </script></body></html>"#;
    let mut browser = page(html);
    browser.set_viewport(800, 600);
    browser.install_document(html.into(), String::new(), HashMap::new());
    let state = |b: &mut BrowserState| {
        run(
            b,
            "[document.querySelectorAll(':popover-open').length, \
              getComputedStyle(p).display, p.matches(':popover-open')].join(' ')",
        )
    };
    assert_eq!(state(&mut browser), "\"0 none false\"");
    run(&mut browser, "p.showPopover()");
    assert_eq!(state(&mut browser), "\"1 block true\"");
    assert_eq!(run(&mut browser, "p.togglePopover()"), "false");
    assert_eq!(state(&mut browser), "\"0 none false\"");
    run(&mut browser, "window.veto = true; p.togglePopover(true)");
    assert_eq!(
        state(&mut browser),
        "\"0 none false\"",
        "beforetoggle vetoed"
    );
    run(
        &mut browser,
        "window.veto = false; p.togglePopover({ force: true })",
    );
    assert_eq!(state(&mut browser), "\"1 block true\"");
    run(&mut browser, "p.hidePopover()");
    assert_eq!(run(&mut browser, "p.popover"), "\"auto\"");
    assert_eq!(
        run(
            &mut browser,
            "try { document.getElementById('plain').showPopover(); 'no' } catch (e) { e.name }"
        ),
        "\"NotSupportedError\""
    );
    // The vetoed opening fires no `toggle`.
    assert_eq!(
        run(&mut browser, "log.join(', ')"),
        "\"before closed>open, toggle open, before open>closed, toggle closed, \
         before closed>open, before closed>open, toggle open, before open>closed, toggle closed\""
    );
    assert!(
        console_errors(&browser).is_empty(),
        "{:?}",
        console_errors(&browser)
    );
}

#[test]
fn dialog_show_modal_refuses_an_already_open_dialog() {
    // HTML's simple cases: `open` is the state; `showModal()` on a dialog
    // opened by `show()` (or detached) throws InvalidStateError, `show()`
    // on a modal one too; a second `showModal()` / `close()` is a no-op.
    let html = r#"<html><body><dialog id="d">x</dialog><script>
        var d = document.getElementById('d');
        function err(f) { try { f(); return 'ok'; } catch (e) { return e.name; } }
      </script></body></html>"#;
    let mut b = page(html);
    assert_eq!(
        run(
            &mut b,
            "[d instanceof HTMLDialogElement, d instanceof HTMLElement, d.open, \
              err(function () { d.show(); }), d.open, err(function () { d.showModal(); }), \
              (d.close('a'), d.open), d.returnValue, err(function () { d.close(); }), \
              err(function () { d.showModal(); }), err(function () { d.showModal(); }), \
              err(function () { d.show(); }), \
              err(function () { document.createElement('dialog').showModal(); }), \
              typeof document.createElement('div').showModal].join(' ')"
        ),
        "\"true true false ok true InvalidStateError false a ok ok ok InvalidStateError InvalidStateError undefined\""
    );
}

// ---- Round 5 step 2a: the diagnosis-table APIs (docs/compat-round5.md) ------

fn console_lines(browser: &BrowserState) -> Vec<String> {
    browser
        .js
        .take_console_messages()
        .into_iter()
        .map(|m| format!("{}: {}", m.level, m.text))
        .collect()
}

#[test]
fn canvas_other_contexts_are_null_and_fingerprint_code_continues() {
    // daum's app bundle fingerprints with a 2D context at top level; with
    // no `getContext` at all it threw and the whole app never rendered.
    // Other context ids are null (no WebGL).
    let mut b = page(
        "<html><body><canvas id=k width=20></canvas><script>\
           var c = document.createElement('canvas');\
           var ctx = c.getContext('2d'), fp;\
           if (ctx) { ctx.fillText('x', 0, 0); fp = c.toDataURL(); } else { fp = 'no-canvas'; }\
           var gl = c.getContext('webgl') || c.getContext('experimental-webgl');\
           var k = document.getElementById('k');\
           var sizes = [c.width, c.height, k.width, k.height];\
           c.width = 64; k.setAttribute('height', 'junk');\
           sizes.push(c.getAttribute('width'), k.height);\
           var result = [ctx === null, gl === null, fp.slice(0, 22), sizes.join(','), c.toDataURL().slice(0, 22),\
                         c instanceof HTMLCanvasElement].join('|');\
           document.body.appendChild(document.createElement('p')).id = 'after';\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "result"),
        "\"false|true|data:image/png;base64,|300,150,20,150,64,150|data:image/png;base64,|true\""
    );
    // The script ran past the canvas code.
    element_by_id(&b, "after");
    assert!(console_errors(&b).is_empty());
}

#[test]
fn lottie_like_fill_style_on_2d_context_does_not_throw() {
    // daum (stage 2, layer 2): lottie-player writes `fillStyle` on the 2D
    // context without a null check, so a null `getContext('2d')` threw
    // "cannot set property 'fillStyle' of null".
    let mut b = page(
        "<html><body><canvas id=k></canvas><script>\
           var c = document.getElementById('k');\
           var ctx = c.getContext('2d');\
           var same = ctx === c.getContext('2d') && ctx.canvas === c\
                      && ctx instanceof CanvasRenderingContext2D;\
           var defaults = [ctx.fillStyle, ctx.strokeStyle, ctx.font, ctx.lineWidth,\
                           ctx.globalAlpha, ctx.globalCompositeOperation, ctx.lineCap,\
                           ctx.textAlign, ctx.textBaseline, ctx.shadowColor,\
                           ctx.imageSmoothingEnabled].join(',');\
           ctx.fillStyle = '#123456'; ctx.lineWidth = 3; ctx.lineWidth = -1;\
           ctx.globalAlpha = 2; ctx.lineCap = 'nope'; ctx.lineJoin = 'round';\
           ctx.save(); ctx.fillStyle = 'red'; ctx.font = '20px serif';\
           var inner = ctx.fillStyle + ',' + ctx.font;\
           ctx.restore(); ctx.restore();\
           var restored = [ctx.fillStyle, ctx.font, ctx.lineWidth, ctx.globalAlpha,\
                           ctx.lineCap, ctx.lineJoin].join(',');\
           ctx.setTransform(1, 0, 0, 1, 0, 0); ctx.beginPath(); ctx.arc(0, 0, 5, 0, 6.3);\
           ctx.fill(); ctx.fillRect(0, 0, 10, 10); ctx.drawImage(c, 0, 0); ctx.fillText('x', 0, 0);\
           var g = ctx.createLinearGradient(0, 0, 1, 1); g.addColorStop(0, 'red');\
           ctx.fillStyle = g; var gradientKept = ctx.fillStyle === g;\
           ctx.setLineDash([2, 3, 4]); var dash = ctx.getLineDash().join(',');\
           ctx.font = 'bold 20px serif';\
           var width = ctx.measureText('ab한d').width;\
           var img = ctx.getImageData(0, 0, 2, 3), sum = 0;\
           for (var i = 0; i < img.data.length; i++) sum += img.data[i];\
           var big; try { ctx.getImageData(0, 0, 100000, 100000); } catch (e) { big = e.name; }\
           var blank = ctx.createImageData(img);\
           c.width = 10;\
           var afterResize = ctx.fillStyle + ',' + (ctx === c.getContext('2d'));\
           var result = [same, defaults, inner, restored, gradientKept,\
                         dash, width, img.width + 'x' + img.height,\
                         img.data.length, sum, big, blank.data.length, afterResize,\
                         c.getContext('webgl'), c.toDataURL().slice(0, 22)].join('|');\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "result"),
        "\"true|#000000,#000000,10px sans-serif,1,1,source-over,butt,start,alphabetic,\
         rgba(0, 0, 0, 0),true|#ff0000,20px serif|#123456,10px sans-serif,3,1,butt,round|true|\
         2,3,4,2,3,4|72|2x3|24|2466|RangeError|24|#000000,true||data:image/png;base64,\""
    );
    assert!(console_errors(&b).is_empty());
}

#[test]
fn console_debug_logs() {
    // daum's ad SDKs call `console.debug` (the round-4 "Na" error); the
    // other console extras land as log lines in the observation's format.
    let b = page(
        "<html><body><script>\
           console.debug('dbg', 1); console.info('inf'); console.trace('tr');\
           console.dir({a: 1}); console.table([1, 2]);\
           console.group('grp'); console.groupCollapsed(); console.groupEnd();\
           console.count(); console.count(); console.count('k'); console.countReset(); console.count();\
           console.time('t'); console.timeLog('t', 'mid'); console.timeEnd('t'); console.timeEnd('t');\
           console.assert(1 === 1, 'fine'); console.assert(false, 'bad', 2); console.assert(0);\
         </script></body></html>",
    );
    let lines = console_lines(&b);
    assert_eq!(
        lines,
        vec![
            "log: dbg 1",
            "log: inf",
            "log: tr",
            "log: [object Object]",
            "log: 1,2",
            "log: grp",
            "log: console.groupCollapsed",
            "log: default: 1",
            "log: default: 2",
            "log: k: 1",
            "log: default: 1",
            "log: t: 0 ms mid",
            "log: t: 0 ms",
            "warn: Timer 't' does not exist",
            "error: Assertion failed: bad 2",
            "error: Assertion failed",
        ]
    );
}

#[test]
fn navigator_platform_is_fixed() {
    // The Kakao SDK builds its client string with
    // `navigator.platform.replace(…)`; undefined killed the SDK and Nuxt's
    // hydration with it (kakaocorp, korea-kr). The values are fixed — the
    // real machine never shows through (determinism, fingerprinting).
    let mut b = page(
        "<html><body><script>\
           var os = 'os/' + navigator.platform.replace(/ /g, '_');\
           try { navigator.platform = 'Win32'; navigator.hardwareConcurrency = 64; } catch (e) {}\
           var result = [os, navigator.platform, navigator.vendor, navigator.hardwareConcurrency,\
                         navigator.maxTouchPoints, navigator.cookieEnabled, navigator.onLine].join('|');\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "result"),
        "\"os/MacIntel|MacIntel|Google Inc.|8|0|true|true\""
    );
}

#[test]
fn anchor_url_parts_resolve_against_base() {
    // hani: axios' `isURLSameOrigin` parses URLs with an `<a>` and reads
    // `a.pathname.charAt(0)`; with no URL parts the Next `_app` chunk threw.
    let mut b = page(
        "<html><body><a id=rel href='../api/x?q=1#h'>r</a><area id=ar href='//cdn.example.test:8443/i.png'>\
         <a id=none>n</a><a id=bad href='http://[::1'>b</a><script>\
           function resolveURL(url) {\
             var a = document.createElement('a'); a.setAttribute('href', url);\
             return { href: a.href, protocol: a.protocol ? a.protocol.replace(/:$/, '') : '',\
                      host: a.host, search: a.search ? a.search.replace(/^\\?/, '') : '',\
                      hash: a.hash ? a.hash.replace(/^#/, '') : '', hostname: a.hostname, port: a.port,\
                      pathname: (a.pathname.charAt(0) === '/') ? a.pathname : '/' + a.pathname };\
           }\
           var here = resolveURL(location.href), api = resolveURL('/v1/items');\
           var same = api.protocol === here.protocol && api.host === here.host;\
           var r = document.getElementById('rel'), ar = document.getElementById('ar');\
           var n = document.getElementById('none'), bad = document.getElementById('bad');\
           var result = [same, api.href, api.pathname,\
             r.href, String(r), r + '', r.origin, r.protocol, r.host, r.hostname, r.port,\
             r.pathname, r.search, r.hash, r.getAttribute('href'),\
             ar.href, ar.host, ar.port, ar.origin,\
             JSON.stringify([n.href, n.pathname, n.origin]),\
             JSON.stringify([bad.href, bad.pathname, bad.host]),\
             r instanceof HTMLAnchorElement, ar instanceof HTMLAreaElement].join('|');\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "result"),
        "\"true|https://www.example.test/v1/items|/v1/items|\
         https://www.example.test/api/x?q=1#h|https://www.example.test/api/x?q=1#h|\
         https://www.example.test/api/x?q=1#h|https://www.example.test|https:|www.example.test|\
         www.example.test||/api/x|?q=1|#h|../api/x?q=1#h|\
         https://cdn.example.test:8443/i.png|cdn.example.test:8443|8443|https://cdn.example.test:8443|\
         [\\\"\\\",\\\"\\\",\\\"\\\"]|[\\\"http://[::1\\\",\\\"\\\",\\\"\\\"]|true|true\""
    );
}

#[test]
fn anchor_pathname_setter_rewrites_href() {
    // Writing a part rewrites the `href` attribute (HTMLHyperlinkElementUtils);
    // the `href` setter stores what it was given, the getter resolves it.
    let mut b = page(
        "<html><body><a id=a href='https://x.test/a?b#c'>a</a><a id=r>r</a><script>\
           var a = document.getElementById('a');\
           a.pathname = '/new path'; var p1 = a.getAttribute('href');\
           a.search = 'q=2'; a.hash = 'top'; a.port = '8080'; a.hostname = 'y.test';\
           var p2 = a.getAttribute('href');\
           a.protocol = 'http'; var p3 = a.href;\
           var r = document.getElementById('r'); r.href = 'next.html';\
           r.search = '?k=v';\
           var result = [p1, p2, p3, r.getAttribute('href'), r.href].join('|');\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "result"),
        "\"https://x.test/new%20path?b#c|https://y.test:8080/new%20path?q=2#top|\
         http://y.test:8080/new%20path?q=2#top|https://www.example.test/docs/next.html?k=v|\
         https://www.example.test/docs/next.html?k=v\""
    );
}

#[test]
fn dataset_reflects_data_attributes() {
    // kakaocorp (tiara's `c.dataset.cookieMonsterSync`), yna, google
    // (`b.dataset.ved`) read `data-*` through `dataset`. Key order is the
    // engine's attribute order (sorted — same as `attributes`), and a
    // custom element still hears about a write made through `dataset`.
    let mut b = page(
        "<html><body><div id=d data-cookie-monster-sync=1 data-ved='abc' data-x-y-z=3 title=t>d</div><script>\
           var d = document.getElementById('d'), ds = d.dataset;\
           var read = [ds.cookieMonsterSync, ds.ved, ds.xYZ, ds.title, 'ved' in ds, ds === d.dataset];\
           ds.fooBar = 7; delete ds.ved;\
           var err = ''; try { ds['bad-name'] = 1; } catch (e) { err = e.name; }\
           var result = [read.join(','), d.getAttribute('data-foo-bar'), d.hasAttribute('data-ved'),\
                         Object.keys(ds).join(','), err, JSON.stringify(ds)].join('|');\
           var seen = [];\
           customElements.define('x-w', class extends HTMLElement {\
             static get observedAttributes() { return ['data-state']; }\
             attributeChangedCallback(n, o, v) { seen.push(n + ':' + o + '>' + v); } });\
           var w = document.createElement('x-w'); w.dataset.state = 'on'; delete w.dataset.state;\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "result + '|' + seen.join(' ')"),
        "\"1,abc,3,,true,true|7|false|cookieMonsterSync,fooBar,xYZ|SyntaxError|\
         {\\\"cookieMonsterSync\\\":\\\"1\\\",\\\"fooBar\\\":\\\"7\\\",\\\"xYZ\\\":\\\"3\\\"}|\
         data-state:null>on data-state:on>null\""
    );
}

#[test]
fn compare_document_position_orders_nodes() {
    // korea-kr: jQuery 3.7.1 sorts sets with `compareDocumentPosition`
    // (the timer callback died there); `contains` is its other half.
    let mut b = page_with_scripts(
        "<html><body><div id=p><span id=a>a</span><span id=b>b</span></div>\
         <script src='https://www.example.test/jquery.js'></script><script>\
           var p = document.getElementById('p'), a = document.getElementById('a'),\
               b = document.getElementById('b'), t = a.firstChild, loose = document.createElement('i');\
           var order = $('#b').add('#a').add('#p').get().map(function (e) { return e.id; }).join(',');\
           var cdp = [a.compareDocumentPosition(b), b.compareDocumentPosition(a),\
                      p.compareDocumentPosition(t), t.compareDocumentPosition(p),\
                      a.compareDocumentPosition(a), document.compareDocumentPosition(b),\
                      loose.compareDocumentPosition(a) & 0x21];\
           var has = [p.contains(t), a.contains(a), a.contains(b), a.contains(null),\
                      document.contains(b), document.contains(loose), document.body.contains(p)];\
           var result = [order, cdp.join(','), has.join(',')].join('|');\
         </script></body></html>",
        &[("https://www.example.test/jquery.js", JQUERY_3_7_1)],
    );
    assert_eq!(
        run(&mut b, "result"),
        "\"p,a,b|4,2,20,10,0,20,33|true,true,false,false,true,false,true\""
    );
}

#[test]
fn performance_mark_uses_engine_clock() {
    // google's timer callbacks call `window.performance.mark`; hani's Next
    // app measures from the legacy `'navigationStart'` name. Times come
    // from the engine clock (deterministic under the agent's virtual
    // clock), and the buffer keeps the newest 10,000 entries.
    let html = "<html><body><script>\
           performance.mark('a');\
           var errs = [];\
           try { performance.measure('m', 'nope'); } catch (e) { errs.push(e.name); }\
           for (var i = 0; i < 10005; i++) performance.mark('n' + i);\
           var many = performance.getEntriesByType('mark');\
           var cap = [many.length, many[0].name, many[many.length - 1].name].join(',');\
           performance.clearMarks(); performance.mark('a');\
         </script></body></html>";
    let mut b = page(html);
    let clock = mb_page::js::FixedClock::from_millis(5_000);
    b.set_js_options(mb_page::js::JsOptions {
        fixed_clock: Some(clock.clone()),
        random_seed: None,
    });
    clock.advance(250);
    let result = run(
        &mut b,
        "var b = performance.mark('b', { detail: 'd' });\
         var m = performance.measure('ab', 'a', 'b');\
         var m2 = performance.measure('toNow', { start: 'a' });\
         var nav = performance.measure('sinceLoad', 'navigationStart').duration;\
         var e = performance.getEntriesByName('ab')[0];\
         performance.clearMarks('a');\
         [cap, errs.join(), performance.now(), b.startTime, b.detail, b.entryType,\
          e.duration, e.startTime, e.entryType, m === e, m2.duration, nav,\
          performance.getEntriesByType('mark').map(function (x) { return x.name; }).join(),\
          performance.getEntries().length, typeof performance.timeOrigin].join('|')",
    );
    assert_eq!(
        result,
        "\"10000,n5,n10004|SyntaxError|250|250|d|mark|250|0|measure|true|250|250|b|4|number\""
    );
}

#[test]
fn css_supports_matches_at_supports() {
    // google: `CSS.supports(…)` at top level. Same answer as the cascade's
    // `@supports` ("supported" = rendered), so script and sheet agree.
    let mut b = page(
        "<html><head><style>\
           #s { color: rgb(1, 1, 1) } @supports (display: ruby) { #s { color: rgb(2, 2, 2) } }\
           #g { color: rgb(1, 1, 1) } @supports (display: grid) { #g { color: rgb(2, 2, 2) } }\
         </style></head><body><p id=s>s</p><p id=g>g</p><script>\
           var sheet = function (id) { return getComputedStyle(document.getElementById(id)).color === 'rgb(2, 2, 2)'; };\
           var result = [CSS.supports('display', 'ruby'), sheet('s'),\
                         CSS.supports('display', 'grid'), sheet('g'),\
                         CSS.supports('(display: flex) and (not (display: frobnicate))'),\
                         CSS.supports('display: flex'), CSS.supports('selector(a > b)'),\
                         CSS.supports('--x', 'anything'), CSS.supports('nonsense'),\
                         CSS.escape('a.b#1'), CSS.escape('1a'), CSS.escape('-'), CSS.escape('x\\0y')].join('|');\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "result"),
        "\"false|false|true|true|true|true|true|true|false|a\\\\.b\\\\#1|\\\\31 a|\\\\-|x\u{FFFD}y\""
    );
}

#[test]
fn audio_play_rejects() {
    // korea-kr's page script builds `new Audio()` up front (the timer
    // callback died on `Audio is not defined`). We have no sound: `play()`
    // rejects like an autoplay-blocked browser, the page's catch runs.
    let mut b = page(
        "<html><body><script>\
           var log = [], a = new Audio('clip.mp3'), b = document.createElement('audio');\
           a.play().then(function () { log.push('played'); }, function (e) { log.push(e.name); });\
           b.play().catch(function (e) { log.push('b:' + e.name); });\
           a.pause(); a.load();\
           var result = [a instanceof HTMLAudioElement, a.tagName, a.getAttribute('src'), a.paused,\
                         a.canPlayType('audio/mpeg') === '', a.isConnected].join('|');\
         </script></body></html>",
    );
    frame(&mut b, 800, 600);
    assert_eq!(
        run(&mut b, "result + '|' + log.join(' ')"),
        "\"true|AUDIO|clip.mp3|true|true|false|NotAllowedError b:NotAllowedError\""
    );
}

// ---- Round 5 step 2 — layer 2 (hani): DOMParser (off-table 1/6) -------------

#[test]
fn dom_parser_parses_html_into_a_detached_document() {
    // hani: DOMPurify parses with `new DOMParser().parseFromString(…,
    // 'text/html')` and finds the body with the page document's own
    // `getElementsByTagName` called on the parsed document. Without
    // DOMParser it fell back to `implementation.createDocument` (missing)
    // and the Next app died. The parsed tree is detached: its scripts
    // never run and the page's own body is never what gets sanitized.
    let mut b = page(
        "<html><body><p id=page>page</p><script>\
           var html = '<remove></remove><p id=x title=t>hi <b>there</b><script>window.ran = 1<\\/script></p>';\
           var d = new DOMParser().parseFromString(html, 'text/html');\
           var body = document.getElementsByTagName.call(d, 'body')[0];\
           var found = [d.nodeType, d.documentElement.nodeName, body === d.body, body !== document.body,\
                        d.getElementById('x').title, d.querySelector('b').textContent,\
                        document.getElementById('x'), typeof window.ran, d.body.firstChild.nodeName];\
           body.removeChild(body.firstChild);\
           var clean = body.innerHTML;\
           document.body.appendChild(body.firstChild);\
           var xml = new DOMParser().parseFromString('<root><item a=\"1\"></item></root>', 'application/xml');\
           var created = document.implementation.createDocument('http://www.w3.org/1999/xhtml', 'template', null);\
           created.documentElement.innerHTML = '<i>x</i>';\
           var bad = ''; try { new DOMParser().parseFromString('x', 'text/plain'); } catch (e) { bad = e.name; }\
           var result = [found.join(','), clean, document.getElementById('x').textContent,\
                         document.getElementById('page').textContent,\
                         xml.documentElement.nodeName + xml.documentElement.firstChild.getAttribute('a'), xml.body,\
                         created.documentElement.innerHTML, created.body === null, bad].join('|');\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "result"),
        "\"9,HTML,true,true,t,there,,undefined,REMOVE|\
         <p id=\\\"x\\\" title=\\\"t\\\">hi <b>there</b><script>window.ran = 1</script></p>|\
         hi therewindow.ran = 1|page|ROOT1||<i>x</i>|true|TypeError\""
    );
}

#[test]
fn has_child_nodes_lets_a_sanitizer_walk_the_tree() {
    // hani layer 3 (off-table 2/6): DOMPurify asks `e.hasChildNodes()` of
    // every element it walks; without it the sanitizer threw and the Next
    // app fell over again.
    let mut b = page(
        "<html><body><div id=d><p>x</p></div><span id=e></span><script>\
           var d = document.getElementById('d'), e = document.getElementById('e');\
           var parsed = new DOMParser().parseFromString('<i>a</i>', 'text/html');\
           var kept = [], it = document.createNodeIterator(d, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT), n;\
           while ((n = it.nextNode())) kept.push(n.nodeName + ':' + n.hasChildNodes());\
           var result = [kept.join(','), e.hasChildNodes(), document.hasChildNodes(),\
                         parsed.hasChildNodes(), parsed.body.hasChildNodes(),\
                         document.createDocumentFragment().hasChildNodes()].join('|');\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "result"),
        "\"DIV:true,P:true,#text:false|false|true|true|true|false\""
    );
}

#[test]
fn image_constructor_builds_an_img() {
    // hani (stage 2, layer 4 — user's one-time exception): Swiper's
    // `loadImage` does `new window.Image()`; without the constructor it
    // threw "not a constructor" and the slider code stopped.
    let mut b = page(
        "<html><body><script>\
           var a = new Image(), s = new Image(10, 20);\
           a.src = 'x.png';\
           var bad; try { Image(); } catch (e) { bad = e.name; }\
           var result = [a.tagName, a instanceof HTMLImageElement, a instanceof Image,\
                         Image.prototype === HTMLImageElement.prototype,\
                         a.getAttribute('src'), a.hasAttribute('width'),\
                         s.getAttribute('width') + 'x' + s.getAttribute('height'),\
                         a.parentNode, document.createElement('img') instanceof HTMLImageElement,\
                         bad].join('|');\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "result"),
        "\"IMG|true|true|true|x.png|false|10x20||true|TypeError\""
    );
}

#[test]
fn is_equal_node_compares_trees() {
    // hani (layer 4): Next's `updateHead` compares the new `<head>` tags
    // with `isEqualNode` before swapping them.
    let mut b = page(
        "<html><head><meta name=a content=1><meta content=1 name=a><meta name=a content=2>\
         </head><body><div id=x class=c><p>hi <b>you</b></p></div>\
         <div class=c id=x><p>hi <b>you</b></p></div><div id=x class=c><p>hi <b>me</b></p></div>\
         <script>\
           var m = document.getElementsByTagName('meta');\
           var d = document.getElementsByTagName('div');\
           var made = document.createElement('meta');\
           made.setAttribute('content', '1'); made.setAttribute('name', 'a');\
           var t1 = document.createTextNode('z'), t2 = document.createTextNode('z');\
           var result = [m[0].isEqualNode(m[1]), m[0].isEqualNode(m[2]), m[0].isEqualNode(made),\
                         d[0].isEqualNode(d[1]), d[0].isEqualNode(d[2]), d[0].isEqualNode(null),\
                         t1.isEqualNode(t2), t1.isEqualNode(m[0]), m[0].isEqualNode(m[0])].join('|');\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "result"),
        "\"true|false|true|true|false|false|true|false|true\""
    );
}

#[test]
fn sloppy_function_arguments_is_empty_array_like() {
    // korea-kr (stage 2b): Nethru's cookie helper reads its own
    // `Nethru_SetCookie.arguments.length`. quickjs-ng answers `undefined`
    // for a sloppy function, so the read threw "length of undefined".
    // The approximation (D10): an empty, frozen arguments object — never
    // the real arguments (that needs an engine patch). Strict functions
    // and arrows still throw, as in Chrome.
    let mut b = page(
        "<html><body><script>\
           function Nethru_SetCookie(name, value) {\
             var argv = Nethru_SetCookie.arguments;\
             var argc = Nethru_SetCookie.arguments.length;\
             var expires = (argc > 2) ? argv[2] : null;\
             return argc + ':' + expires;\
           }\
           var r1 = Nethru_SetCookie('a', 'b', 'c');\
           var a = (function f() { return f.arguments; })();\
           var plain = function () {};\
           var strict; try { (function g() { 'use strict'; return g.arguments; })(); } catch (e) { strict = e.name; }\
           var arrow; try { var h = () => h.arguments; h(); } catch (e) { arrow = e.name; }\
           var result = [r1, a.length, Object.isFrozen(a), Object.prototype.toString.call(a),\
                         a === plain.arguments, strict, arrow].join('|');\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "result"),
        "\"0:null|0|true|[object Arguments]|true|TypeError|TypeError\""
    );
    assert!(console_errors(&b).is_empty());
}

#[test]
fn readable_stream_reader_reads_enqueued_chunks() {
    // velog (stage 2c): Next's app router builds
    // `new ReadableStream({ start(c) { … c.enqueue(…); c.close(); } })` and
    // React's flight client reads it with `getReader().read()` until done.
    let mut b = page(
        "<html><body><script>\
           var enc = new TextEncoder(), dec = new TextDecoder(), log = [], errs = [], ctl;\
           var s = new ReadableStream({ start: function (c) { ctl = c; c.enqueue(enc.encode('ab')); } });\
           var before = [s.locked, ctl.desiredSize].join(',');\
           var r = s.getReader();\
           var second; try { s.getReader(); } catch (e) { second = e.name; }\
           function pump() {\
             return r.read().then(function (x) {\
               if (x.done) { log.push('done:' + x.value); return; }\
               log.push(dec.decode(x.value)); return pump();\
             });\
           }\
           pump();\
           ctl.enqueue(enc.encode('cd'));\
           ctl.close();\
           var late; try { ctl.enqueue(1); } catch (e) { late = e.name; }\
           var bad = new ReadableStream({ start: function (c) { c.error(new TypeError('boom')); } });\
           bad.getReader().read().then(null, function (e) { errs.push('read:' + e.message); });\
           var pulls = 0;\
           var pulled = new ReadableStream({ pull: function (c) { pulls++; c.enqueue(pulls); } });\
           var pr = pulled.getReader();\
           pr.read().then(function (x) { errs.push('pull:' + x.value); pr.releaseLock();\
             errs.push('locked:' + pulled.locked); return pulled.cancel('stop'); })\
             .then(function () { errs.push('cancelled'); });\
           var result = [typeof ReadableStream, before, s.locked, second, late,\
                         s instanceof ReadableStream].join('|');\
         </script></body></html>",
    );
    assert_eq!(
        run(
            &mut b,
            "result + '|' + log.join(' ') + '|' + errs.join(' ')"
        ),
        "\"function|false,0|true|TypeError|TypeError|true|ab cd done:undefined|\
         read:boom pull:1 locked:false cancelled\""
    );
    assert!(console_errors(&b).is_empty());
}

#[test]
fn response_body_streams_whole_body_once() {
    // 2c: `Response.body` is a stream of the whole body as one chunk; the
    // body can be read once — `bodyUsed`, a second read rejects.
    use std::io::{Read, Write};
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 2048];
            let _ = stream.read(&mut request).unwrap();
            let body = "{\"k\":\"héllo\"}";
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
        }
    });
    let mut b = page(&format!(
        "<html><body><script>\
           var url = 'http://127.0.0.1:{port}/data', out = [], out2 = [];\
           fetch(url).then(function (res) {{\
             var body = res.body;\
             out.push(body === res.body, body instanceof ReadableStream, res.bodyUsed);\
             var r = body.getReader();\
             return r.read().then(function (x) {{\
               out.push(new TextDecoder().decode(x.value), x.value instanceof Uint8Array, res.bodyUsed);\
               return r.read();\
             }}).then(function (x) {{ out.push(x.done); return res.text(); }})\
               .then(null, function (e) {{ out.push(e.name); }});\
           }});\
           fetch(url).then(function (res) {{\
             return res.json().then(function (j) {{ out2.push(j.k, res.bodyUsed); return res.text(); }})\
               .then(null, function (e) {{ out2.push(e.name); }});\
           }});\
         </script></body></html>"
    ));
    server.join().unwrap();
    assert_eq!(
        run(&mut b, "out.join(',') + '|' + out2.join(',')"),
        "\"true,true,false,{\\\"k\\\":\\\"héllo\\\"},true,true,true,TypeError|héllo,true,TypeError\""
    );
}

#[test]
fn get_root_node_returns_tree_root_and_document_for_connected_nodes() {
    // velog (stage 2c layer 2 — off-table 5/6): React 19 finds its resource
    // root with `typeof e.getRootNode == "function" ? e.getRootNode() :
    // e.ownerDocument`; with no `getRootNode` and the root being `document`
    // it got `null` and threw "Minified React error #446".
    let mut b = page(
        "<html><body><p id=p>hi</p><script>\
           var p = document.getElementById('p');\
           var reactRoot = typeof document.getRootNode == 'function'\
                           ? document.getRootNode() : document.ownerDocument;\
           var lone = document.createElement('div'), kid = document.createElement('span');\
           lone.appendChild(kid);\
           var parsed = new DOMParser().parseFromString('<b>x</b>', 'text/html');\
           var frag = document.createDocumentFragment();\
           var result = [typeof Node.prototype.getRootNode, reactRoot === document,\
                         p.getRootNode() === document, p.firstChild.getRootNode() === document,\
                         p.getRootNode({ composed: true }) === document,\
                         kid.getRootNode() === lone, lone.getRootNode() === lone,\
                         parsed.body.firstChild.getRootNode() === parsed,\
                         parsed.getRootNode() === parsed, frag.getRootNode() === frag].join(',');\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "result"),
        "\"function,true,true,true,true,true,true,true,true,true\""
    );
    assert!(console_errors(&b).is_empty());
}

#[test]
fn document_title_reads_and_writes_the_title_element() {
    // d2 (stage 3 — off-table 1/6): Naver's `wcslog.js`, now loaded as a
    // dynamic script, reads `document.title.substring(…)` in its `load`
    // listener; with no `title` it threw "cannot read property 'substring'
    // of undefined". Getter: the first `<title>`'s text with ASCII
    // whitespace stripped and collapsed; setter: replace that text, or make
    // a `<title>` in `<head>`.
    let mut b = page(
        "<html><head><title>\n  Hello \t  world </title><title>second</title></head>\
         <body><script>\
           var r = [JSON.stringify(document.title), document.title.substring(0, 5)];\
           document.title = 'New  title';\
           r.push(document.getElementsByTagName('title')[0].textContent, document.title,\
                  document.getElementsByTagName('title').length);\
           var result = r.join('|');\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "result"),
        "\"\\\"Hello world\\\"|Hello|New  title|New title|2\""
    );
    let mut empty = page(
        "<html><head></head><body><script>\
           var r = [JSON.stringify(document.title)];\
           document.title = 'Made';\
           var t = document.head.getElementsByTagName('title');\
           r.push(t.length, t[0] && t[0].textContent, document.title);\
           var result = r.join('|');\
         </script></body></html>",
    );
    assert_eq!(run(&mut empty, "result"), "\"\\\"\\\"|1|Made|Made\"");
    assert!(console_errors(&b).is_empty() && console_errors(&empty).is_empty());
}

// ---- compat round 6 1a: comment nodes -------------------------------------

#[test]
fn comments_are_child_nodes_but_not_text_or_children() {
    let mut b = page(
        "<html><body><div id=d>a<!--x-->b<i>c</i></div>\
         <script>\
           var d = document.getElementById('d'), c = d.childNodes[1];\
           var before = [d.childNodes.length, c.nodeType, c instanceof Comment, c instanceof CharacterData,\
                         c.nodeName, c.data, c.nodeValue, c.textContent, c.length, c.parentNode === d,\
                         c.nextSibling.data, d.textContent, d.children.length, d.innerHTML].join(',');\
           c.data = 'yz';\
           var made = document.createComment('q'); d.appendChild(made);\
           var copy = made.cloneNode();\
           var after = [d.innerHTML, d.lastChild === made, copy.data, copy !== made, copy.parentNode,\
                        made.isEqualNode(copy), c.isEqualNode(made)].join(',');\
           c.remove();\
           var removed = [d.childNodes.length, d.innerHTML].join(',');\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "before"),
        "\"4,8,true,true,#comment,x,x,x,1,true,b,abc,1,a<!--x-->b<i>c</i>\""
    );
    assert_eq!(
        run(&mut b, "after"),
        "\"a<!--yz-->b<i>c</i><!--q-->,true,q,true,,true,false\""
    );
    assert_eq!(run(&mut b, "removed"), "\"4,ab<i>c</i><!--q-->\"");
    assert!(console_errors(&b).is_empty());
}

#[test]
fn inner_html_round_trips_comments_and_a_tree_walker_shows_them() {
    let mut b = page(
        "<html><body><div id=d></div>\
         <script>\
           var d = document.getElementById('d');\
           d.innerHTML = '<!--a--><p>t<!--b--></p>';\
           var w = document.createTreeWalker(d, NodeFilter.SHOW_COMMENT), seen = [];\
           while (w.nextNode()) seen.push(w.currentNode.data);\
           var all = document.createTreeWalker(d, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT), kinds = [];\
           while (all.nextNode()) kinds.push(all.currentNode.nodeType);\
           var result = [d.innerHTML, seen.join('+'), kinds.join('')].join('|');\
         </script></body></html>",
    );
    assert_eq!(run(&mut b, "result"), "\"<!--a--><p>t<!--b--></p>|a+b|13\"");
}

#[test]
fn a_fragment_is_a_real_node_with_the_parent_node_surface() {
    // Compat round 6 1b: DocumentFragment is an arena node — Node,
    // ParentNode and selector lookups work on it; inserting it moves its
    // children and empties it.
    let mut b = page(
        "<html><body><div id=d><hr id=hr></div>\
         <script>\
           var f = document.createDocumentFragment();\
           f.append('t', document.createElement('p'));\
           f.prepend(document.createComment('c'));\
           var p = f.querySelector('p'); p.id = 'pp';\
           var shape = [f.nodeType, f.nodeName, f instanceof DocumentFragment, f.childNodes.length,\
                        f.firstChild.nodeType, f.lastChild === p, p.parentNode === f, p.parentElement,\
                        f.children.length, f.textContent, f.getElementById('pp') === p,\
                        p.getRootNode() === f, f.querySelectorAll('* > p').length,\
                        f.hasChildNodes()].join(',');\
           var copy = f.cloneNode(true);\
           var cloned = [copy.childNodes.length, copy.lastChild !== p, f.childNodes.length].join(',');\
           f.removeChild(f.firstChild);\
           var d = document.getElementById('d');\
           d.insertBefore(f, document.getElementById('hr'));\
           var moved = [f.childNodes.length, d.innerHTML, p.parentNode === d, p.getRootNode() === document].join(',');\
           var g = document.createDocumentFragment(); g.appendChild(document.createElement('b'));\
           d.replaceChild(g, document.getElementById('hr'));\
           var replaced = d.innerHTML;\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "shape"),
        "\"11,#document-fragment,true,3,8,true,true,,1,t,true,true,0,true\""
    );
    assert_eq!(run(&mut b, "cloned"), "\"3,true,3\"");
    assert_eq!(
        run(&mut b, "moved"),
        "\"0,t<p id=\\\"pp\\\"></p><hr id=\\\"hr\\\">,true,true\""
    );
    assert_eq!(run(&mut b, "replaced"), "\"t<p id=\\\"pp\\\"></p><b></b>\"");
    assert!(console_errors(&b).is_empty(), "{:?}", console_errors(&b));
}

// ---- compat round 6 4b: shadow DOM's JS surface and events ---------------

/// A host with an open root: `<div id=wrap><slot></slot></div>` and a
/// `<button id=inner>` inside; a light `<span id=light>` slotted.
const SHADOW_EVENTS: &str = "<html><body><div id=outer><x-a id=host><span id=light>l</span></x-a></div>\
    <script>\
      var host = document.getElementById('host');\
      var root = host.attachShadow({ mode: 'open' });\
      root.innerHTML = '<div id=wrap><slot id=slot></slot></div><button id=inner>b</button>';\
      var inner = root.getElementById('inner'), slot = root.getElementById('slot');\
      var light = document.getElementById('light'), outer = document.getElementById('outer');\
      var log = [];\
      function name(n) { return n === window ? 'window' : n === document ? 'document'\
        : n === root ? 'root' : n.id || n.nodeName.toLowerCase(); }\
      function watch(n) { n.addEventListener('ping', function (e) {\
        log.push(name(e.currentTarget) + ':' + name(e.target) + ':' + e.eventPhase); }); }\
      [inner, root, slot, host, outer, document, window, light].forEach(watch);\
    </script></body></html>";

#[test]
fn events_from_a_shadow_tree_are_retargeted_and_stop_at_the_root_unless_composed() {
    let mut b = page(SHADOW_EVENTS);
    // Composed: the host and everything outside see the host — the host
    // at target (phase 2).
    run(
        &mut b,
        "log = []; inner.dispatchEvent(new Event('ping', { bubbles: true, composed: true }));",
    );
    assert_eq!(
        run(&mut b, "log.join(' ')"),
        "\"inner:inner:2 root:inner:3 host:host:2 outer:host:3 document:host:3 window:host:3\""
    );
    // Not composed: it stays in the shadow tree.
    run(
        &mut b,
        "log = []; inner.dispatchEvent(new Event('ping', { bubbles: true }));",
    );
    assert_eq!(
        run(&mut b, "log.join(' ')"),
        "\"inner:inner:2 root:inner:3\""
    );
    // A non-bubbling composed event still reaches the host's own
    // listeners (at target), not its ancestors' bubble listeners.
    run(
        &mut b,
        "log = []; inner.dispatchEvent(new Event('ping', { composed: true }));",
    );
    assert_eq!(
        run(&mut b, "log.join(' ')"),
        "\"inner:inner:2 host:host:2\""
    );
    // composedPath() during dispatch, [] after.
    run(
        &mut b,
        "var seen = null, ev = new Event('pong', { bubbles: true, composed: true });\
         host.addEventListener('pong', function (e) { seen = e.composedPath().map(name).join(','); });\
         inner.dispatchEvent(ev);",
    );
    assert_eq!(
        run(&mut b, "seen + '|' + ev.composedPath().length"),
        "\"inner,root,host,outer,body,html,document,window|0\""
    );
    assert!(console_errors(&b).is_empty(), "{:?}", console_errors(&b));
}

#[test]
fn a_slotted_node_s_event_goes_through_its_slot_and_engine_events_are_composed() {
    let mut b = page(SHADOW_EVENTS);
    run(
        &mut b,
        "log = []; light.dispatchEvent(new Event('ping', { bubbles: true }));",
    );
    assert_eq!(
        run(&mut b, "log.join(' ')"),
        "\"light:light:2 slot:light:3 root:light:3 host:light:3 outer:light:3 document:light:3 window:light:3\""
    );
    // An engine click on the shadow button: the document sees the host;
    // `change`-like engine events are not composed.
    run(
        &mut b,
        "var clicks = [];\
         document.addEventListener('click', function (e) { clicks.push(e.target.id + ':' + e.composed); });\
         root.addEventListener('click', function (e) { clicks.push('root:' + e.target.id); });",
    );
    let id: u32 = run(&mut b, "inner._nodeId").parse().unwrap();
    b.js.dispatch_event(NodeId::from_raw(id), "click");
    assert_eq!(run(&mut b, "clicks.join(' ')"), "\"root:inner host:true\"");
    assert!(console_errors(&b).is_empty(), "{:?}", console_errors(&b));
}

#[test]
fn slots_report_their_assigned_nodes_and_signal_changes() {
    let mut b = page(
        "<html><body><x-s id=h>text<b id=one slot=a>1</b><i id=two>2</i></x-s>\
         <script>\
           var h = document.getElementById('h');\
           var r = h.attachShadow({ mode: 'open' });\
           r.innerHTML = '<slot id=sa name=a></slot><slot id=sd><em id=fb>fallback</em></slot>' +\
             '<slot id=empty name=none><u id=fb2>f</u></slot>';\
           var sa = r.getElementById('sa'), sd = r.getElementById('sd'), empty = r.getElementById('empty');\
           var changes = [];\
           r.addEventListener('slotchange', function (e) { changes.push(e.target.id + ':' + e.composed); });\
           h.addEventListener('slotchange', function () { changes.push('host!'); });\
         </script></body></html>",
    );
    assert_eq!(
        run(
            &mut b,
            "[sa.assignedNodes().map(function (n) { return n.id; }).join(),\
              sd.assignedNodes().length, sd.assignedElements().map(function (n) { return n.id; }).join(),\
              document.getElementById('one').assignedSlot === sa,\
              h.firstChild.assignedSlot === sd,\
              empty.assignedNodes().length,\
              empty.assignedNodes({ flatten: true }).map(function (n) { return n.id; }).join(),\
              sa instanceof HTMLSlotElement].join('|')"
        ),
        "\"one|2|two|true|true|0|fb2|true\""
    );
    // The initial assignment was signalled once per slot; a later insert
    // signals its slot (bubbling to the root, never composed to the host).
    run(
        &mut b,
        "changes.sort(); var first = changes.join(' '); changes = [];",
    );
    assert_eq!(run(&mut b, "first"), "\"sa:false sd:false\"");
    run(
        &mut b,
        "var c = document.createElement('span'); c.slot = 'a'; c.setAttribute('slot', 'a');\
         h.appendChild(c); Promise.resolve().then(function () {});",
    );
    assert_eq!(run(&mut b, "changes.join(' ')"), "\"sa:false\"");
    assert!(console_errors(&b).is_empty(), "{:?}", console_errors(&b));
}

#[test]
fn defined_follows_the_custom_element_registry() {
    let mut b = page(
        "<html><head><style>x-late { color: rgb(1, 2, 3) } x-late:not(:defined) { color: rgb(9, 9, 9) }</style>\
         </head><body><x-late id=a></x-late><x-host id=h></x-host><font-face id=r></font-face><p id=p></p>\
         <script>\
           var a = document.getElementById('a');\
           var r = document.getElementById('h').attachShadow({ mode: 'open' });\
           r.innerHTML = '<x-late id=deep></x-late>';\
           var deep = r.getElementById('deep');\
           var before = [a.matches(':defined'), getComputedStyle(a).color,\
                         document.getElementById('r').matches(':defined'),\
                         document.getElementById('p').matches(':defined')].join();\
           var upgraded = [];\
           customElements.define('x-late', class extends HTMLElement {\
             connectedCallback() { upgraded.push(this.id); } });\
           var after = [a.matches(':defined'), getComputedStyle(a).color, deep.matches(':defined'),\
                        document.createElement('x-late').matches(':defined'),\
                        document.createElement('x-never').matches(':defined')].join();\
         </script></body></html>",
    );
    assert_eq!(run(&mut b, "before"), "\"false,rgb(9, 9, 9),true,true\"");
    // `define` upgrades the one inside the shadow tree too (shadow-including
    // tree order).
    assert_eq!(
        run(&mut b, "after + '|' + upgraded.join()"),
        "\"true,rgb(1, 2, 3),true,true,false|a,deep\""
    );
    assert!(console_errors(&b).is_empty(), "{:?}", console_errors(&b));
}

#[test]
fn nodes_inserted_into_a_shadow_root_run_their_scripts_and_reactions() {
    let mut b = page(
        "<html><body><div id=h></div>\
         <script>\
           var seen = [];\
           customElements.define('x-in', class extends HTMLElement {\
             connectedCallback() { seen.push('connected:' + this.getRootNode().nodeType); } });\
           var r = document.getElementById('h').attachShadow({ mode: 'open' });\
           r.appendChild(document.createElement('x-in'));\
           var s = document.createElement('script'); s.textContent = 'seen.push(\"script\")';\
           r.appendChild(s);\
         </script></body></html>",
    );
    assert_eq!(run(&mut b, "seen.join()"), "\"connected:11,script\"");
    assert!(console_errors(&b).is_empty(), "{:?}", console_errors(&b));
}

#[test]
fn lit_hydration_helpers_attribute_names_comment_siblings_and_shadow_dialogs() {
    // Compat round 6 4c (mdn's Lit): `getAttributeNames` / `hasAttributes`
    // (template preparation), `nextElementSibling` on a comment (the
    // `<!--lit-node N-->` marker), and a dialog in a shadow tree is
    // connected for `showModal`.
    let mut b = page(
        "<html><body><div id=d><!--marker--><p id=p b=2 a=1></p></div><x-h id=h></x-h>\
         <script>\
           var p = document.getElementById('p');\
           var c = document.getElementById('d').firstChild;\
           var r = document.getElementById('h').attachShadow({ mode: 'open' });\
           r.innerHTML = '<dialog id=dlg>x</dialog>';\
           var dlg = r.getElementById('dlg');\
           dlg.showModal();\
           var shape = [p.getAttributeNames().length, p.getAttributeNames().indexOf('a') >= 0,\
             p.hasAttributes(), document.createElement('i').hasAttributes(),\
             c.nodeType, c.nextElementSibling === p, c.previousElementSibling,\
             dlg.open].join();\
         </script></body></html>",
    );
    assert_eq!(run(&mut b, "shape"), "\"3,true,true,false,8,true,,true\"");
    assert!(console_errors(&b).is_empty(), "{:?}", console_errors(&b));
}

#[test]
fn attach_shadow_makes_a_root_on_valid_hosts() {
    // Compat round 6, minimal `attachShadow` (pulled forward from step 4):
    // the root is an arena fragment with the ShadowRoot surface; the host
    // keeps its light DOM. Since 4a a connected host's shadow tree is
    // connected (`isConnected` — shadow-including). Since 4b a closed root
    // answers `host.shadowRoot` too (D5 가 — closed acts as open but for
    // `mode`).
    let mut b = page(
        "<html><body><x-card id=h><span>light</span></x-card><div id=c></div><input id=i>\
         <script>\
           var h = document.getElementById('h');\
           var r = h.attachShadow({ mode: 'open' });\
           r.innerHTML = '<p id=in>shadow</p>';\
           var p = r.querySelector('p');\
           var shape = [r instanceof ShadowRoot, r instanceof DocumentFragment, r.nodeType, r.mode,\
                        r.host === h, h.shadowRoot === r, r.innerHTML, p.getRootNode() === r,\
                        p.getRootNode({ composed: true }) === document, p.isConnected,\
                        h.innerHTML, h.childNodes.length, document.getElementById('in'),\
                        r.getElementById('in') === p, r.delegatesFocus, r.slotAssignment].join(',');\
           function err(f) { try { f(); return 'none'; } catch (e) { return e.name; } }\
           var c = document.getElementById('c');\
           var hidden = c.attachShadow({ mode: 'closed' });\
           var refusals = [c.shadowRoot === hidden, hidden.mode, hidden.host === c,\
                           err(function () { h.attachShadow({ mode: 'open' }); }),\
                           err(function () { document.getElementById('i').attachShadow({ mode: 'open' }); }),\
                           err(function () { document.createElement('x-other').attachShadow({}); }),\
                           err(function () { document.createElement('x-other').attachShadow({ mode: 'x' }); }),\
                           err(function () { p.appendChild(h); }),\
                           err(function () { r.appendChild(document.body); })].join(',');\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "shape"),
        "\"true,true,11,open,true,true,<p id=\\\"in\\\">shadow</p>,true,true,true,\
         <span>light</span>,1,,true,false,named\""
    );
    assert_eq!(
        run(&mut b, "refusals"),
        "\"true,closed,true,NotSupportedError,NotSupportedError,TypeError,TypeError,TypeError,TypeError\""
    );
    assert!(console_errors(&b).is_empty(), "{:?}", console_errors(&b));
}

#[test]
fn template_content_is_parsed_serialized_cloned_and_imported() {
    let mut b = page(
        "<html><body><table id=tb><tbody></tbody></table>\
         <template id=t><tr><td>a</td></tr></template>\
         <script>\
           var t = document.getElementById('t');\
           var parsed = [t.childNodes.length, t.content === t.content, t.content.nodeType,\
                         t.content.firstChild.localName, t.innerHTML, t instanceof HTMLTemplateElement].join(',');\
           var made = document.createElement('template');\
           made.innerHTML = '<td>x</td><!--c-->';\
           var set = [made.childNodes.length, made.content.childNodes.length, made.innerHTML].join(',');\
           var deep = made.cloneNode(true), shallow = made.cloneNode(false);\
           var clones = [deep.innerHTML, shallow.innerHTML, deep.content !== made.content].join(',');\
           var imported = document.importNode(t.content, true);\
           var tb = document.getElementById('tb');\
           tb.tBodies[0].appendChild(imported);\
           var table = [tb instanceof HTMLTableElement, tb.tBodies.length, tb.querySelectorAll('td').length,\
                        t.content.childNodes.length, document.querySelectorAll('td').length].join(',');\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "parsed"),
        "\"0,true,11,tr,<tr><td>a</td></tr>,true\""
    );
    assert_eq!(run(&mut b, "set"), "\"0,2,<td>x</td><!--c-->\"");
    assert_eq!(run(&mut b, "clones"), "\"<td>x</td><!--c-->,,true\"");
    // The template's own content is never in the document: one `<td>`.
    assert_eq!(run(&mut b, "table"), "\"true,1,1,1,1\"");
    assert!(console_errors(&b).is_empty(), "{:?}", console_errors(&b));
}

#[test]
fn small_document_and_window_apis_from_round_6_d7() {
    // Compat round 6 1c: `referrer`, `compatMode`, window sizes, the
    // style declaration's `in` / keys, `removeAttributeNode` and a minimal
    // `iframe.contentWindow`.
    let mut b = page(
        "<html><body><div id=d data-a=1 data-b=2 title=t style=\"visibility: hidden\"></div>\
         <iframe id=f src=\"https://other.test/\"></iframe>\
         <script>\
           var d = document.getElementById('d');\
           var doc = [document.referrer === '', document.compatMode,\
                      innerWidth > 0, innerWidth === outerWidth, innerHeight === outerHeight,\
                      innerWidth === screen.width].join(',');\
           var keys = Object.keys(d.style);\
           var style = ['visibility' in d.style, 'cssFloat' in d.style, 'background-color' in d.style,\
                        '--x' in d.style, 'fooBar' in d.style, 'setProperty' in d.style,\
                        keys.indexOf('color') >= 0, keys.indexOf('borderTopWidth') >= 0,\
                        d.style.visibility].join(',');\
           var attrs = d.attributes, removed = 0;\
           while (attrs.length) { d.removeAttributeNode(attrs[0]); removed++; }\
           var threw = '';\
           try { d.removeAttributeNode({ name: 'nope' }); } catch (e) { threw = e.name; }\
           var f = document.getElementById('f'), w = f.contentWindow;\
           var frame = [typeof w.postMessage, w === f.contentWindow, w.postMessage('x', '*'),\
                        f instanceof HTMLIFrameElement].join(',');\
           f.remove();\
           var gone = f.contentWindow;\
           innerWidth = 5;\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "doc"),
        "\"true,CSS1Compat,true,true,true,true\""
    );
    assert_eq!(
        run(&mut b, "style"),
        "\"true,true,true,false,false,true,true,true,hidden\""
    );
    assert_eq!(
        run(&mut b, "[removed, d.attributes.length, threw].join(',')"),
        "\"5,0,NotFoundError\""
    );
    assert_eq!(run(&mut b, "frame"), "\"function,true,,true\"");
    assert_eq!(run(&mut b, "gone"), "null");
    assert_eq!(run(&mut b, "innerWidth"), "5", "a page may assign over it");
    assert!(console_errors(&b).is_empty(), "{:?}", console_errors(&b));
}

#[test]
fn the_node_cap_refuses_new_nodes_with_one_console_line() {
    // Compat round 6 D11 (the cap is 2,000,000 — lowered here).
    let mut b = page("<html><body><div id=d><i>x</i></div></body></html>");
    let used = b.parsed_document.borrow().live_node_count();
    b.parsed_document.borrow_mut().set_node_limit(used + 2);
    run(
        &mut b,
        "var made = [document.createElement('p'), document.createTextNode('t')];\
         var errors = [];\
         function attempt(f) { try { f(); errors.push('ok'); } catch (e) { errors.push(e.name); } }\
         attempt(function () { document.createElement('p'); });\
         attempt(function () { document.createComment('c'); });\
         attempt(function () { document.createDocumentFragment(); });\
         attempt(function () { document.getElementById('d').cloneNode(true); });\
         attempt(function () { document.getElementById('d').innerHTML = '<b>y</b>'; });\
         attempt(function () { document.getElementById('d').insertAdjacentHTML('beforeend', '<b>y</b>'); });\
         attempt(function () { document.getElementById('d').textContent = 'z'; });\
         attempt(function () { document.getElementById('d').textContent = ''; });",
    );
    assert_eq!(
        run(&mut b, "errors.join(',')"),
        "\"QuotaExceededError,QuotaExceededError,QuotaExceededError,QuotaExceededError,\
QuotaExceededError,QuotaExceededError,QuotaExceededError,ok\""
    );
    let messages = b.js.take_console_messages();
    let notes: Vec<_> = messages
        .iter()
        .filter(|m| m.text.contains("limit of 2000000 nodes"))
        .collect();
    assert_eq!(notes.len(), 1, "{messages:?}");
    assert_eq!(notes[0].level, "warn");
}

// ---- compat round 7 stage 2: request bodies --------------------------------

/// A local server that answers `n` requests with 200 "ok" and keeps each
/// raw request (head + body, read to its Content-Length).
fn record_requests(n: usize) -> (u16, std::thread::JoinHandle<Vec<Vec<u8>>>) {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let mut requests = Vec::new();
        for _ in 0..n {
            let (mut stream, _) = listener.accept().unwrap();
            let mut raw = Vec::new();
            let mut buf = [0; 4096];
            loop {
                let got = stream.read(&mut buf).unwrap();
                raw.extend_from_slice(&buf[..got]);
                let Some(end) = raw.windows(4).position(|w| w == b"\r\n\r\n") else {
                    if got == 0 {
                        break;
                    }
                    continue;
                };
                let head = String::from_utf8_lossy(&raw[..end]).to_ascii_lowercase();
                let length: usize = head
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length:"))
                    .map_or(0, |v| v.trim().parse().unwrap());
                if raw.len() >= end + 4 + length || got == 0 {
                    break;
                }
            }
            let _ = stream.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
            );
            requests.push(raw);
        }
        requests
    });
    (port, server)
}

/// A recorded request's lower-cased head lines and its body.
fn split_request(raw: &[u8]) -> (Vec<String>, Vec<u8>) {
    let end = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&raw[..end])
        .lines()
        .map(str::to_ascii_lowercase)
        .collect();
    (head, raw[end + 4..].to_vec())
}

fn header<'a>(head: &'a [String], name: &str) -> Option<&'a str> {
    head.iter()
        .find_map(|l| l.strip_prefix(&format!("{name}:")))
        .map(str::trim)
}

#[test]
fn fetch_and_xhr_send_form_data_blob_params_and_text_bodies() {
    let (port, server) = record_requests(5);
    let mut b = page(&format!(
        "<html><body><form id=f><input name=q value='안녕'></form><script>\
           var url = 'http://127.0.0.1:{port}/log', out = [];\
           var fd = new FormData(document.getElementById('f'));\
           fd.append('file', new Blob([new Uint8Array([0, 255, 10])], {{ type: 'application/x-bin' }}), 'a.bin');\
           fetch(url, {{ method: 'POST', body: fd }}).then(function (r) {{ out.push(r.status); }});\
           fetch(url, {{ method: 'POST', body: new Blob(['한'], {{ type: 'text/x-k' }}) }});\
           fetch(url, {{ method: 'POST', body: new URLSearchParams('a=1&b=two words'),\
                         headers: new Headers([['X-Mine', ' v ']]) }});\
           var x = new XMLHttpRequest(); x.open('POST', url); x.send(new Uint8Array([1, 2, 3]));\
           var y = new XMLHttpRequest(); y.open('POST', url);\
           y.setRequestHeader('Content-Type', 'application/json'); y.send('{{}}');\
         </script></body></html>"
    ));
    let requests = server.join().unwrap();
    b.js.drain_pending_jobs();
    assert_eq!(run(&mut b, "out.join()"), "\"200\"");

    // The five go out together (round 7 4c): told apart by their type.
    let parsed: Vec<(Vec<String>, Vec<u8>)> = requests.iter().map(|r| split_request(r)).collect();
    let with_type = |wanted: Option<&str>| {
        parsed
            .iter()
            .find(|(head, _)| match (wanted, header(head, "content-type")) {
                (Some(wanted), Some(found)) => found.starts_with(wanted),
                (None, None) => true,
                _ => false,
            })
            .cloned()
            .unwrap()
    };

    let (head, body) = with_type(Some("multipart/form-data"));
    let ctype = header(&head, "content-type").unwrap();
    assert!(
        ctype.starts_with("multipart/form-data; boundary="),
        "{ctype}"
    );
    // The boundary as sent (the head above is lower-cased).
    let boundary =
        String::from_utf8_lossy(&body[2..body.iter().position(|&c| c == b'\r').unwrap()])
            .to_string();
    assert_eq!(
        ctype,
        format!(
            "multipart/form-data; boundary={}",
            boundary.to_ascii_lowercase()
        )
    );
    let mut expected = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"q\"\r\n\r\n안녕\r\n\
         --{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.bin\"\r\n\
         Content-Type: application/x-bin\r\n\r\n"
    )
    .into_bytes();
    expected.extend_from_slice(&[0, 255, 10]);
    expected.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    assert_eq!(body, expected, "{}", String::from_utf8_lossy(&body));

    let (head, body) = with_type(Some("text/x-k"));
    assert_eq!(header(&head, "content-type"), Some("text/x-k"));
    assert_eq!(body, "한".as_bytes());

    let (head, body) = with_type(Some("application/x-www-form-urlencoded"));
    assert_eq!(
        header(&head, "content-type"),
        Some("application/x-www-form-urlencoded;charset=utf-8")
    );
    assert_eq!(header(&head, "x-mine"), Some("v"));
    assert_eq!(body, b"a=1&b=two+words");

    let (head, body) = with_type(None);
    assert_eq!(header(&head, "content-type"), None);
    assert_eq!(body, [1, 2, 3]);

    let (head, body) = with_type(Some("application/json"));
    assert_eq!(header(&head, "content-type"), Some("application/json"));
    assert_eq!(body, b"{}");
}

#[test]
fn headers_is_a_global_constructor() {
    // velog's GraphQL client builds `new Headers(...)` before its POST
    // (compat round 6 — "Headers is not defined").
    let mut b = page(
        "<html><body><script>\
           var h = new Headers({ 'Content-Type': 'a/b', 'X-A': '1' });\
           h.append('x-a', '2'); h.append('Set-Cookie', 'k=1'); h.append('set-cookie', 'j=2');\
           var copy = new Headers(h); copy.set('X-A', 'z'); copy.delete('content-type');\
           var errs = [];\
           try { h.append('bad name', 'v'); } catch (e) { errs.push(e.name); }\
           try { h.set('x', 'a\\nb'); } catch (e) { errs.push(e.name); }\
           try { new Headers([['a']]); } catch (e) { errs.push(e.name); }\
           try { Headers(); } catch (e) { errs.push(e.name); }\
           var result = [h.get('X-A'), h.get('missing'), h.has('content-type'),\
             Array.from(h.keys()).join('+'), h.getSetCookie().join('+'),\
             Array.from(copy).map(function (e) { return e.join(':'); }).join('+'),\
             Object.prototype.toString.call(h), errs.join('+')].join('|');\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut b, "result"),
        "\"1, 2||true|content-type+set-cookie+set-cookie+x-a|k=1+j=2|\
         set-cookie:k=1+set-cookie:j=2+x-a:z|[object Headers]|TypeError+TypeError+TypeError+TypeError\""
    );
}

#[test]
fn send_beacon_queues_a_post_after_the_script() {
    // naver's logger (`nlog2`) reads `navigator.sendBeacon` while it is
    // evaluated. The POST leaves after the calling script (a queued task),
    // through fetch's path: the synchronous XHR sent after the call
    // reaches the server first.
    let (port, server) = record_requests(3);
    let mut b = page(&format!(
        "<html><body><script>\
           var url = 'http://127.0.0.1:{port}/b';\
           var fd = new FormData(); fd.append('ev', 'view');\
           var r = [navigator.sendBeacon(url, fd), navigator.sendBeacon(url + '?t=1', 'text')];\
           var x = new XMLHttpRequest(); x.open('POST', url, false); x.send('sync');\
           var errs = [];\
           try {{ navigator.sendBeacon('ftp://h/x', 'a'); }} catch (e) {{ errs.push(e.name); }}\
           try {{ navigator.sendBeacon('http://[', 'a'); }} catch (e) {{ errs.push(e.name); }}\
           r.push(navigator.sendBeacon(url, new Array(70000).join('x')), typeof navigator.sendBeacon);\
         </script></body></html>"
    ));
    b.js.drain_pending_jobs();
    let requests = server.join().unwrap();
    assert_eq!(
        run(&mut b, "r.join() + '|' + errs.join()"),
        "\"true,true,false,function|TypeError,TypeError\""
    );
    let heads: Vec<String> = requests
        .iter()
        .map(|raw| split_request(raw).0[0].clone())
        .collect();
    // The synchronous XHR leaves first; the two beacons leave together
    // afterwards (each on its own worker), so their order is not fixed.
    assert_eq!(heads[0], "post /b http/1.1");
    assert_eq!(split_request(&requests[0]).1, b"sync");
    let beacon = |path: &str| {
        let i = heads.iter().rposition(|h| h == path).unwrap();
        assert!(i > 0, "{heads:?}");
        split_request(&requests[i])
    };
    let (head, body) = beacon("post /b http/1.1");
    assert!(
        header(&head, "content-type").is_some_and(|c| c.starts_with("multipart/form-data")),
        "{head:?}"
    );
    assert!(String::from_utf8_lossy(&body).contains("name=\"ev\"\r\n\r\nview\r\n"));
    assert_eq!(beacon("post /b?t=1 http/1.1").1, b"text");
}

#[test]
fn send_beacon_to_an_unreachable_host_is_quiet() {
    // A beacon that can't be sent (no server; offline replay misses the
    // cache the same way) still returns true and leaves no error behind.
    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let mut b = page(&format!(
        "<html><body><script>\
           var ok = navigator.sendBeacon('http://127.0.0.1:{port}/gone', new Blob(['x']));\
         </script></body></html>"
    ));
    b.js.drain_pending_jobs();
    assert_eq!(run(&mut b, "ok"), "true");
    let errors: Vec<String> =
        b.js.take_console_messages()
            .into_iter()
            .filter(|m| m.level == "error")
            .map(|m| m.text)
            .collect();
    assert!(errors.is_empty(), "{errors:?}");
}

// ---- compat round 7 3h: the small JS API bundle ------------------------------

#[test]
fn dom_matrix_reads_a_computed_transform_as_chrome_prints_it() {
    // apple's gallery: `new DOMMatrix(getComputedStyle(el).transform)`.
    // The computed value is the resolved matrix (percentages against the
    // border box), not the authored functions; no transform is `none`.
    let mut b = page(
        "<html><body style='margin:0'>\
         <div id=t style='width:100px;height:20px;transform:translate(-50%, 10px) scale(2)'></div>\
         <div id=n style='width:10px;height:10px'></div></body></html>",
    );
    let _ = b.display_list(800, 600, &Default::default());
    assert_eq!(
        run(
            &mut b,
            "[getComputedStyle(document.getElementById('t')).transform,\
              getComputedStyle(document.getElementById('n')).getPropertyValue('transform')].join(' | ')"
        ),
        "\"matrix(2, 0, 0, 2, -50, 10) | none\""
    );
    assert_eq!(
        run(
            &mut b,
            "var m = new DOMMatrix(getComputedStyle(document.getElementById('t')).transform);\
             [m.a, m.d, m.e, m.f, m.m41, m.is2D, m.isIdentity,\
              new DOMMatrix(getComputedStyle(document.getElementById('n')).transform).isIdentity].join()"
        ),
        "\"2,2,-50,10,-50,true,false,true\""
    );
}

#[test]
fn dom_matrix_constructors_and_methods() {
    let mut b = page("<html><body></body></html>");
    // Constructors: empty, `none`, sequences of 6 / 16, matrix3d, and the
    // plain functions; anything else is a SyntaxError.
    assert_eq!(
        run(
            &mut b,
            "[new DOMMatrix().isIdentity, new DOMMatrix('none').toString(),\
              new DOMMatrix([1, 2, 3, 4, 5, 6]).toString(),\
              new DOMMatrix([1,0,0,0, 0,1,0,0, 0,0,1,0, 7,8,9,1]).is2D,\
              new DOMMatrix('matrix3d(1,0,0,0, 0,1,0,0, 0,0,1,0, 7,8,9,1)').m43,\
              new DOMMatrix('translate(10px, 20px) rotate(90deg)').toString().replace(/e-\\d+/g, '')].join(' | ')"
        ),
        "\"true | matrix(1, 0, 0, 1, 0, 0) | matrix(1, 2, 3, 4, 5, 6) | false | 9 | matrix(6.123233995736766, 1, -1, 6.123233995736766, 10, 20)\""
    );
    assert_eq!(
        run(
            &mut b,
            "var e; try { new DOMMatrix('translate(1em)'); } catch (x) { e = x.name; } e"
        ),
        "\"SyntaxError\""
    );
    // multiply / translate / scale / inverse, read-only copies vs `…Self`.
    assert_eq!(
        run(
            &mut b,
            "var m = new DOMMatrix().translate(10, 20).scale(2);\
             var inv = m.inverse(); var id = m.multiply(inv);\
             var p = m.transformPoint(new DOMPoint(1, 1));\
             var s = new DOMMatrix(); s.translateSelf(5, 0).scaleSelf(3, 3, 1, 0, 0);\
             var ro = new DOMMatrixReadOnly([1, 0, 0, 1, 4, 0]); var moved = ro.translate(1, 0);\
             [m.toString(), inv.toString(), id.isIdentity, p.x + ',' + p.y,\
              s.toString(), ro.e, moved.e, moved instanceof DOMMatrix,\
              new DOMMatrix([0, 0, 0, 0, 0, 0]).inverse().is2D,\
              new DOMMatrix().translate(0, 0, 5).is2D].join(' | ')"
        ),
        "\"matrix(2, 0, 0, 2, 10, 20) | matrix(0.5, 0, 0, 0.5, -5, -10) | true | 12,22 | matrix(3, 0, 0, 3, 5, 0) | 4 | 5 | true | false | false\""
    );
}

#[test]
fn offset_parent_left_and_top_measure_from_the_padding_edge() {
    // kakaocorp's vue-slick reads `slide.offsetLeft`. CSSOM View: the
    // nearest positioned ancestor's padding edge (its border is skipped),
    // a static `body` measures from the document origin (Chrome),
    // td/th/table for a static element, null without a box or when fixed.
    let mut b = page(
        "<html><body style='margin:8px'>\
         <div style='height:30px'></div>\
         <div id=rel style='position:relative;margin-left:40px;border:5px solid;padding:10px;width:300px'>\
           <div style='margin-left:7px'><span id=inner style='display:block;margin-top:3px;width:50px;height:10px'></span></div>\
           <div id=abs style='position:absolute;left:100px;top:2px;width:10px;height:10px'></div>\
         </div>\
         <div id=plain style='width:20px;height:20px'></div>\
         <table style='border-spacing:0'><tr><td id=cell style='padding:0'><div id=incell style='width:5px;height:5px'></div></td></tr></table>\
         <div id=none style='display:none'></div>\
         <div id=fix style='position:fixed;top:0;left:0;width:5px;height:5px'></div>\
         <script>function off(id) { var e = document.getElementById(id); var p = e.offsetParent;\
           return [p ? (p.id || p.tagName) : 'null', e.offsetLeft, e.offsetTop, e.offsetWidth].join(); }</script>\
         </body></html>",
    );
    // Before the first layout there is no box: null and zeros.
    assert_eq!(run(&mut b, "off('inner')"), "\"null,0,0,0\"");
    let _ = b.display_list(800, 600, &Default::default());
    assert_eq!(run(&mut b, "off('inner')"), "\"rel,17,13,50\"");
    assert_eq!(run(&mut b, "off('abs')"), "\"rel,100,2,10\"");
    assert_eq!(run(&mut b, "off('rel')"), "\"BODY,48,38,330\"");
    assert_eq!(run(&mut b, "off('plain')"), "\"BODY,8,81,20\"");
    assert_eq!(run(&mut b, "off('incell')"), "\"cell,0,0,5\"");
    assert_eq!(run(&mut b, "off('none')"), "\"null,0,0,0\"");
    assert_eq!(run(&mut b, "off('fix')"), "\"null,0,0,5\"");
    assert_eq!(run(&mut b, "document.body.offsetParent === null"), "true");
}

#[test]
fn report_error_fires_an_error_event_and_logs_unless_cancelled() {
    let mut b = page(
        "<html><body><script>var seen = [];\
         window.addEventListener('error', function (e) { seen.push(e.type + ':' + e.message + ':' + (e.error && e.error.message));\
           if (e.message === 'quiet') e.preventDefault(); });</script></body></html>",
    );
    let _ = console_errors(&b);
    run(
        &mut b,
        "reportError(new Error('boom')); reportError(new Error('quiet'))",
    );
    assert_eq!(
        run(&mut b, "seen.join('|')"),
        "\"error:boom:boom|error:quiet:quiet\""
    );
    let errors = console_errors(&b);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("boom"), "{errors:?}");
}

#[test]
fn get_attribute_node_and_set_attribute_node() {
    let mut b = page("<html><body><div id=d data-x='1'></div></body></html>");
    assert_eq!(
        run(
            &mut b,
            "var d = document.getElementById('d'); var a = d.getAttributeNode('DATA-X');\
             a.value = '2'; var old = d.setAttributeNode({ name: 'data-x', value: '3' });\
             [a instanceof Attr, a.name, old.value, d.getAttribute('data-x'),\
              d.getAttributeNode('missing'), d.setAttributeNode({ name: 'n', value: 'v' })].join()"
        ),
        "\"true,data-x,2,3,,\""
    );
}

#[test]
fn document_fonts_is_a_settled_font_face_set() {
    let mut b = page(
        "<html><body><script>var log = [];\
         document.fonts.ready.then(function (f) { log.push('ready:' + (f === document.fonts)); });\
         document.fonts.load('16px Foo').then(function (l) { log.push('load:' + l.length); });</script></body></html>",
    );
    let _ = b.display_list(800, 600, &Default::default());
    assert_eq!(
        run(
            &mut b,
            "var f = {}; document.fonts.add(f);\
             [log.join(' '), document.fonts.status, document.fonts.check('12px x'),\
              document.fonts.has(f), document.fonts.size, Array.from(document.fonts).length,\
              document.fonts instanceof FontFaceSet].join()"
        ),
        "\"ready:true load:0,loaded,true,true,1,1,true\""
    );
}

#[test]
fn performance_observer_observes_nothing() {
    let mut b = page("<html><body></body></html>");
    assert_eq!(
        run(
            &mut b,
            "var calls = 0; var o = new PerformanceObserver(function () { calls++; });\
             o.observe({ type: 'largest-contentful-paint', buffered: true }); performance.mark('m');\
             var r = o.takeRecords(); o.disconnect();\
             [calls, r.length, PerformanceObserver.supportedEntryTypes.length].join()"
        ),
        "\"0,0,0\""
    );
    let _ = b.display_list(800, 600, &Default::default());
    assert_eq!(run(&mut b, "calls"), "0");
}

#[test]
fn get_selection_is_an_empty_selection() {
    let mut b = page("<html><body><p id=p>text</p></body></html>");
    assert_eq!(
        run(
            &mut b,
            "var s = window.getSelection();\
             [s === document.getSelection(), s instanceof Selection, s.rangeCount, s.type,\
              s.isCollapsed, String(s) === '', s.anchorNode].join()"
        ),
        "\"true,true,0,None,true,true,\""
    );
    assert_eq!(
        run(
            &mut b,
            "var e; try { s.getRangeAt(0); } catch (x) { e = x.name; }\
             s.addRange({ collapsed: false, toString: function () { return 'hi'; } });\
             var t = [e, s.rangeCount, s.toString(), s.type]; s.removeAllRanges(); t.push(s.rangeCount); t.join()"
        ),
        "\"IndexSizeError,1,hi,Range,0\""
    );
}

#[test]
fn the_page_is_the_top_level_window_and_document_url_is_its_address() {
    // daum: `top.location` read of undefined; then an ad script read
    // `top.document.URL`.
    let mut b = page("<html><body></body></html>");
    assert_eq!(
        run(
            &mut b,
            "[top === window, parent === window, frames === window, opener, frameElement,\
              top.location.href === location.href, document.URL, document.documentURI].join()"
        ),
        format!("\"true,true,true,,,true,{PAGE_URL},{PAGE_URL}\"")
    );
}

// ---- compat round 7 4h: what github's console asked for ------------------

#[test]
fn a_constructed_style_sheet_takes_rules_and_applies_nowhere() {
    // github's lazy custom-element loader: `new CSSStyleSheet()` +
    // `insertRule(sel + '{}')` + `deleteRule(0)` checks each selector; a
    // throw drops the selector (its elements never load).
    let mut b = page("<html><body><p id=p class=x>t</p></body></html>");
    assert_eq!(
        run(
            &mut b,
            "var s = new CSSStyleSheet();\
             var a = [s instanceof CSSStyleSheet, s.cssRules.length, s.href, s.ownerNode];\
             a.push(s.insertRule('.x { color: red }'), s.insertRule('p{}', 1), s.cssRules.length,\
                    s.cssRules[0].selectorText, s.cssRules[1].cssText);\
             s.deleteRule(0); a.push(s.cssRules.length, s.cssRules[0].selectorText);\
             var e = []; try { s.insertRule('a{} b{}'); } catch (x) { e.push(x.name); }\
             try { s.insertRule('a{}', 5); } catch (x) { e.push(x.name); }\
             try { s.deleteRule(3); } catch (x) { e.push(x.name); }\
             try { CSSStyleSheet(); } catch (x) { e.push(x.constructor.name); }\
             a.push(e.join('/'), 'replace' in CSSStyleSheet.prototype, 'replaceSync' in CSSStyleSheet.prototype,\
                    'adoptedStyleSheets' in document);\
             a.push(new CSSStyleSheet({ media: 'print', disabled: true }).media.mediaText,\
                    new CSSStyleSheet({ disabled: true }).disabled, document.styleSheets.length);\
             a.join()"
        ),
        "\"true,0,,,0,1,2,.x,p{},1,p,SyntaxError/IndexSizeError/IndexSizeError/TypeError,false,false,false,print,true,0\""
    );
    // github's check, as its bundle writes it: a valid selector passes.
    assert_eq!(
        run(
            &mut b,
            "var frag, sheet; function valid(e) { try { (frag ||= document.createDocumentFragment()).querySelector(e);\
               var t = sheet ||= new CSSStyleSheet; t.insertRule(`${e}{}`); t.deleteRule(0); return true; }\
               catch (x) { return x.name; } }\
             [valid('.js-feature[data-x=\"1\"]'), valid('include-fragment:not([src])'), valid('a{')].join()"
        ),
        "\"true,true,SyntaxError\""
    );
    // Nothing applies it: the paragraph keeps its colour.
    assert_eq!(
        run(
            &mut b,
            "getComputedStyle(document.getElementById('p')).color"
        ),
        "\"rgb(0, 0, 0)\""
    );
}

#[test]
fn document_domain_is_the_host_name() {
    // github's cookie helper: `document.domain` or "Unable to get document
    // domain".
    let mut b = page("<html><body></body></html>");
    assert_eq!(
        run(
            &mut b,
            "var a = [document.domain];\
             try { document.domain = 'other.test'; } catch (x) { a.push(x.name); }\
             try { document.domain = 'test'; } catch (x) { a.push(x.name); }\
             document.domain = 'example.test'; a.push(document.domain); a.join()"
        ),
        "\"www.example.test,SecurityError,SecurityError,example.test\""
    );
}

#[test]
fn ranges_select_compare_and_stringify() {
    let mut b = page(
        "<html><body><div id=d><p id=a>Hello <b id=b>big</b> world</p><p id=c>Second</p></div></body></html>",
    );
    assert_eq!(
        run(
            &mut b,
            "var r = document.createRange(); var a = document.getElementById('a');\
             var out = [r instanceof Range, r.collapsed, r.startContainer === document, r.startOffset];\
             r.selectNodeContents(a);\
             out.push(r.startContainer === a, r.endOffset, r.toString(), r.commonAncestorContainer === a);\
             var t = a.firstChild; r.setStart(t, 2); r.setEnd(a.lastChild, 3);\
             out.push(r.toString(), r.commonAncestorContainer === a);\
             r.setEnd(document.getElementById('c').firstChild, 3);\
             out.push(r.toString(), r.commonAncestorContainer === document.getElementById('d'));\
             var c = r.cloneRange(); c.collapse(true);\
             out.push(c.collapsed, c.startOffset, r.collapsed, c.compareBoundaryPoints(Range.START_TO_START, r),\
                      r.compareBoundaryPoints(Range.END_TO_END, c));\
             r.selectNode(document.getElementById('b'));\
             out.push(r.startContainer === a, r.startOffset, r.endOffset, r.toString(),\
                      r.intersectsNode(a), r.intersectsNode(document.getElementById('c')),\
                      r.isPointInRange(document.getElementById('b').firstChild, 1), r.comparePoint(a, 0));\
             r.setStart(a, 3); out.push(r.collapsed, r.startOffset, r.endOffset);\
             var e = []; try { r.setStart(t, 99); } catch (x) { e.push(x.name); }\
             try { r.selectNode(document); } catch (x) { e.push(x.name); }\
             out.push(e.join('/')); r.detach();\
             var f = r.createContextualFragment('<i>x</i>y'); out.push(f.childNodes.length, f.firstChild.tagName);\
             out.join()"
        ),
        "\"true,true,true,0,true,3,Hello big world,true,llo big wo,true,llo big worldSec,true,true,2,false,0,1,true,1,2,big,true,false,true,-1,true,3,3,IndexSizeError/InvalidNodeTypeError,2,I\""
    );
}

#[test]
fn range_rects_come_from_the_layout() {
    // React DOM (github): a text node's boxes through
    // `ownerDocument.createRange()` + `selectNodeContents` +
    // `getClientRects`, in a ResizeObserver callback.
    let mut b = page(
        "<html><body style='margin:0'><div id=d style='width:300px;height:40px'>hello</div>\
         <p id=p style='margin:0;width:100px;height:20px'>x</p></body></html>",
    );
    frame(&mut b, 800, 600);
    let got = run(
        &mut b,
        "var d = document.getElementById('d'); var r = d.ownerDocument.createRange();\
         r.selectNodeContents(d.firstChild); var list = r.getClientRects();\
         var t = list[0]; var out = [list.length, t.top, t.height > 0, t.width > 0, t.width < 300];\
         r.selectNode(d); var q = r.getBoundingClientRect(); out.push(q.left, q.top, q.width, q.height);\
         r.setStartBefore(d); r.setEndAfter(document.getElementById('p')); q = r.getBoundingClientRect();\
         out.push(q.width, q.height);\
         r.collapse(true); q = r.getBoundingClientRect(); out.push(r.getClientRects().length, q.width);\
         out.join()",
    );
    assert_eq!(got, "\"1,0,true,true,true,0,0,300,40,300,60,0,0\"");
    // A text right in a flex or grid box is where its lines are, not where the
    // item around it is.
    for display in ["flex", "grid", "flex;flex-direction:column"] {
        let mut b = page(&format!(
            "<html><body style='margin:0'><a id=a style='display:{display}'>News</a></body></html>"
        ));
        frame(&mut b, 800, 600);
        let got = run(
            &mut b,
            "var r = document.createRange(); r.selectNodeContents(document.getElementById('a').firstChild);\
             var q = r.getBoundingClientRect(); [r.getClientRects().length, q.width > 0, q.width < 100].join()",
        );
        assert_eq!(got, "\"1,true,true\"", "{display}");
    }
}

#[test]
fn outer_html_reads_and_replaces_the_element() {
    let mut b = page(
        "<html><body><div id=d><p id=p class=\"a&quot;b\">x &amp; <b>y</b></p><br id=br><span id=s>z</span></div></body></html>",
    );
    assert_eq!(
        run(
            &mut b,
            "var p = document.getElementById('p');\
             [p.outerHTML, document.getElementById('br').outerHTML].join('|')"
        ),
        // Attributes come out in name order, as `innerHTML` writes them
        // (Chrome keeps source order) — the shared serializer.
        "\"<p class=\\\"a&quot;b\\\" id=\\\"p\\\">x &amp; <b>y</b></p>|<br id=\\\"br\\\">\""
    );
    assert_eq!(
        run(
            &mut b,
            "var s = document.getElementById('s'); s.outerHTML = '<i>1</i><u>2</u>';\
             var lone = document.createElement('em'); lone.outerHTML = '<q>no</q>';\
             [document.getElementById('d').innerHTML.slice(-16), s.parentNode, lone.tagName].join('|')"
        ),
        "\"<i>1</i><u>2</u>||EM\""
    );
}

#[test]
fn media_elements_are_paused_stubs() {
    let mut b = page(
        "<html><body><video id=v muted autoplay playsinline poster=p.png></video><audio id=a></audio></body></html>",
    );
    assert_eq!(
        run(
            &mut b,
            "var v = document.getElementById('v'), a = document.getElementById('a');\
             var out = [v instanceof HTMLVideoElement, v instanceof HTMLMediaElement, a instanceof HTMLMediaElement,\
                        Object.getPrototypeOf(HTMLAudioElement.prototype) === HTMLMediaElement.prototype,\
                        v.paused, v.muted, a.muted, v.autoplay, v.playsInline, v.poster, v.readyState,\
                        isNaN(v.duration), v.currentTime, v.canPlayType('video/mp4') === '', v.buffered.length,\
                        v.crossOrigin, HTMLMediaElement.HAVE_ENOUGH_DATA, v.videoWidth];\
             v.currentTime = 12.5; v.muted = false; a.volume = 0.5; v.pause(); v.load();\
             out.push(v.currentTime, v.muted, v.defaultMuted, a.volume, v.paused);\
             try { a.volume = 2; } catch (e) { out.push(e.name); }\
             var r = 'pending'; v.play().then(function () { r = 'played'; }, function (e) { r = e.name; });\
             var r2 = 'pending'; new Audio().play().catch(function (e) { r2 = e.name; });\
             out.join()"
        ),
        "\"true,true,true,true,true,true,false,true,true,p.png,0,true,0,true,0,,4,0,12.5,false,true,0.5,true,IndexSizeError\""
    );
    assert_eq!(
        run(&mut b, "r + ',' + r2"),
        "\"NotAllowedError,NotAllowedError\""
    );
}

#[test]
fn navigator_java_is_off_and_link_attributes_reflect() {
    // apple: `navigator.javaEnabled()`; its locale switcher reads
    // `link.hreflang.split('-')`.
    let mut b = page(
        "<html><head><link id=l rel=alternate hreflang=en-GB href=/uk/ integrity=sha-x crossorigin></head>\
         <body><a id=a href=/x hreflang=ko-KR download=f.txt type=text/plain>a</a><link id=m rel=x></body></html>",
    );
    assert_eq!(
        run(
            &mut b,
            "var l = document.getElementById('l'), a = document.getElementById('a'), m = document.getElementById('m');\
             var out = [navigator.javaEnabled(), l.hreflang.split('-')[1], l.integrity, l.crossOrigin, m.crossOrigin,\
                        m.hreflang, a.hreflang, a.download, a.type];\
             m.hreflang = 'fr'; out.push(m.getAttribute('hreflang')); out.join()"
        ),
        "\"false,GB,sha-x,anonymous,,,ko-KR,f.txt,text/plain,fr\""
    );
}

// ---- compat round 7 4h: `Intl` (github's code view died on it) ----

/// github's code view evaluates this at the top of its module; with no
/// `Intl` the module — the one that fills the commit cells — never ran.
/// Expected strings are Chrome's en-US (` ` before AM/PM shown as a
/// space).
#[test]
fn to_locale_string_is_intls() {
    let mut b = page("<p>x</p>");
    assert_eq!(
        run(
            &mut b,
            "var d = new Date(Date.UTC(2027, 0, 2, 15, 4, 5)), u = { timeZone: 'UTC' }, errs = [];\
             function t(o) { return Object.assign({}, u, o); }\
             [1234567, { valueOf: 0, toLocaleString: Number.prototype.toLocaleString }, NaN].forEach(function (n) {\
               try { errs.push(n.toLocaleString()); } catch (e) { errs.push(e.name); } });\
             try { (1).toLocaleString('not a tag'); } catch (e) { errs.push(e.name); }\
             try { d.toLocaleDateString('en', { timeStyle: 'short' }); } catch (e) { errs.push(e.name); }\
             [(1234567.891).toLocaleString(), (-1234).toLocaleString('ko-KR'), (0.256).toLocaleString('en', { style: 'percent' }),\
              (39900).toLocaleString('ko-KR', { style: 'currency', currency: 'KRW' }),\
              (1234.5).toLocaleString(undefined, { minimumFractionDigits: 2 }), 12345678901234567890n.toLocaleString(),\
              [1234, 5].toLocaleString(), d.toLocaleString('en-US', u), d.toLocaleDateString('en-US', u),\
              d.toLocaleTimeString('en-US', u), d.toLocaleDateString('en-US', t({ month: 'long', day: 'numeric' })),\
              d.toLocaleDateString('en-US', t({ hour: 'numeric' })), d.toLocaleTimeString([], t({ hour: '2-digit', minute: '2-digit' })),\
              d.toLocaleString('en-US', t({ dateStyle: 'medium' })), new Date(NaN).toLocaleDateString('en', null),\
              d.toLocaleTimeString() === new Intl.DateTimeFormat('en', { hour: 'numeric', minute: 'numeric', second: 'numeric' }).format(d)]\
             .concat(errs).join('|').replace(/\\u202f/g, ' ')"
        ),
        "\"1,234,567.891|-1,234|26%|₩39,900|1,234.50|12,345,678,901,234,567,890|1,234,5|1/2/2027, 3:04:05 PM|\
         1/2/2027|3:04:05 PM|January 2|1/2/2027, 3 PM|03:04 PM|Jan 2, 2027|Invalid Date|true|\
         1,234,567|TypeError|NaN|RangeError|TypeError\""
    );
    // A big integer keeps every digit, whatever the options.
    assert_eq!(
        run(
            &mut b,
            "var n = 12345678901234567890n, f = new Intl.NumberFormat('en', { style: 'currency', currency: 'USD' });\
             [n.toLocaleString('en', {}), (-n).toLocaleString('en', { useGrouping: false }), f.format(n),\
              n.toLocaleString('en', { maximumSignificantDigits: 3 }), 995n.toLocaleString('en', { maximumSignificantDigits: 2 }),\
              [7n, 0n, 0, 0.5].map(function (x) { return x.toLocaleString('en', { minimumSignificantDigits: 3 }); }), 7n.toLocaleString('en', { minimumIntegerDigits: 3 }),\
              n.toLocaleString('en', { style: 'percent' }), 0n.toLocaleString(), (10n ** 400n).toLocaleString('en', {}).length,\
              1234567n.toLocaleString('en', { notation: 'compact' })].join('|')"
        ),
        "\"12,345,678,901,234,567,890|-12345678901234567890|$12,345,678,901,234,567,890.00|\
         12,300,000,000,000,000,000|1,000|7.00,0.00,0.00,0.500|007|1,234,567,890,123,456,789,000%|0|534|1.2M\""
    );
}

#[test]
fn intl_date_time_format_speaks_en_us() {
    let mut b = page("<p>x</p>");
    assert_eq!(
        run(
            &mut b,
            "var d = new Date(Date.UTC(2026, 11, 11, 15, 4, 5, 678));\
             function f(o) { return new Intl.DateTimeFormat('en-US', Object.assign({ timeZone: 'UTC' }, o))\
               .format(d).replace(/\\u202f/g, ' '); }\
             [f({ dateStyle: 'long' }), f({ dateStyle: 'full' }), f({ dateStyle: 'medium' }),\
              f({ dateStyle: 'short' }), f({}), f({ timeStyle: 'short' }),\
              f({ dateStyle: 'medium', timeStyle: 'short' }), f({ dateStyle: 'long', timeStyle: 'long' }),\
              f({ weekday: 'short', month: 'short', day: 'numeric' }),\
              f({ hour: 'numeric', minute: '2-digit', hour12: false }), f({ month: 'long', year: 'numeric' }),\
              f({ hour: 'numeric', timeZone: '+09:00' }), f({ hour: '2-digit', minute: '2-digit' }),\
              f({ second: 'numeric', fractionalSecondDigits: 2 })].join('|')"
        ),
        "\"December 11, 2026|Friday, December 11, 2026|Dec 11, 2026|12/11/26|12/11/2026|3:04 PM|\
         Dec 11, 2026, 3:04 PM|December 11, 2026 at 3:04:05 PM UTC|Fri, Dec 11|15:04|December 2026|\
         12 AM|03:04 PM|5.67\""
    );
    // relative-time-element's hour-cycle probe; parts; bound `format`;
    // no zone = the zone `Date`'s local getters use.
    assert_eq!(
        run(
            &mut b,
            "var u = new Intl.DateTimeFormat('en-US', { timeZone: 'utc', month: 'short', day: 'numeric' });\
             var local = new Intl.DateTimeFormat('en-US', { hour: 'numeric', hour12: false }).format(d);\
             [new Intl.DateTimeFormat([], { hour: 'numeric' }).resolvedOptions().hour12,\
              u.resolvedOptions().locale, u.resolvedOptions().timeZone,\
              u.formatToParts(d).map(function (p) { return p.type; }).join('+'),\
              [d].map(u.format)[0], Intl.DateTimeFormat('de-DE', { timeZone: 'UTC' }).format(0),\
              local === String(d.getHours()).padStart(2, '0')].join('|')"
        ),
        "\"true|en-US|UTC|month+literal+day|Dec 11|1/1/1970|true\""
    );
    assert_eq!(
        run(
            &mut b,
            "var errs = [];\
             try { new Intl.DateTimeFormat('en', { timeZone: 'Not a zone' }); } catch (e) { errs.push(e.name); }\
             try { new Intl.DateTimeFormat('en').format(NaN); } catch (e) { errs.push(e.name); }\
             try { new Intl.DateTimeFormat('en', { dateStyle: 'long', year: 'numeric' }); } catch (e) { errs.push(e.name); }\
             try { Intl.RelativeTimeFormat(); } catch (e) { errs.push(e.name); }\
             errs.join()"
        ),
        "\"RangeError,RangeError,TypeError,TypeError\""
    );
}

#[test]
fn intl_numbers_lists_plurals_and_relative_time_speak_en_us() {
    let mut b = page("<p>x</p>");
    assert_eq!(
        run(
            &mut b,
            "function n(v, o) { return new Intl.NumberFormat('en-US', o).format(v); }\
             [n(1234567.891), n(1234.5, { style: 'currency', currency: 'USD' }),\
              n(1234.5, { style: 'currency', currency: 'JPY' }), n(0.256, { style: 'percent' }),\
              n(1234, { notation: 'compact' }), n(12345, { notation: 'compact' }),\
              n(999999, { notation: 'compact' }), n(1500000, { notation: 'compact' }),\
              n(2.5, { maximumFractionDigits: 0 }), n(-0), n(5, { signDisplay: 'exceptZero' }),\
              n(1234.5, { useGrouping: false }), n(3.14159, { maximumSignificantDigits: 3 }),\
              n(5, { style: 'unit', unit: 'kilometer' }), n(-3, { style: 'currency', currency: 'EUR' })].join('|')"
        ),
        "\"1,234,567.891|$1,234.50|¥1,235|26%|1.2K|12K|1M|1.5M|3|-0|+5|1234.5|3.14|5 km|-€3.00\""
    );
    assert_eq!(
        run(
            &mut b,
            "var auto = new Intl.RelativeTimeFormat('en', { numeric: 'auto' });\
             var always = new Intl.RelativeTimeFormat('en');\
             var short = new Intl.RelativeTimeFormat('en', { style: 'short' });\
             [auto.format(-1, 'day'), auto.format(0, 'second'), auto.format(-3, 'days'), always.format(2, 'hour'),\
              always.format(1, 'month'), always.format(-1, 'day'), short.format(-5, 'minute'),\
              short.format(-3, 'day'), short.format(2, 'year'), always.format(1234, 'second')].join('|')"
        ),
        "\"yesterday|now|3 days ago|in 2 hours|in 1 month|1 day ago|5 min. ago|3 days ago|in 2 yr.|in 1,234 seconds\""
    );
    assert_eq!(
        run(
            &mut b,
            "var pr = new Intl.PluralRules('en'), po = new Intl.PluralRules('en', { type: 'ordinal' });\
             var c = new Intl.Collator('en', { numeric: true });\
             var loc = new Intl.Locale('ko-kr');\
             [new Intl.ListFormat('en').format(['a', 'b', 'c']),\
              new Intl.ListFormat('en', { type: 'disjunction' }).format(['a', 'b']),\
              new Intl.ListFormat('en', { style: 'short' }).format(['a', 'b', 'c']),\
              pr.select(1), pr.select(2), po.select(22), po.select(13), po.select(23),\
              ['b', 'a', 'B', '10', '9', 'é'].sort(c.compare).join(' '),\
              new Intl.Collator('en', { sensitivity: 'base' }).compare('a', 'Á'),\
              loc.baseName, loc.language, loc.region, Intl.getCanonicalLocales('EN-us')[0],\
              Intl.NumberFormat.supportedLocalesOf(['en-GB', 'ko']).join(' '),\
              Object.prototype.toString.call(Intl)].join('|')"
        ),
        "\"a, b, and c|a or b|a, b, & c|one|other|two|other|few|9 10 a b B é|0|ko-KR|ko|KR|en-US|en-GB|[object Intl]\""
    );
}

/// github's React Router wraps every route loader in `new Request(url,
/// {signal})`; with no `Request` the loader threw and the code view never
/// asked for its commit cells.
#[test]
fn request_and_response_construct_like_fetch() {
    let mut b = page("<p>x</p>");
    assert_eq!(
        run(
            &mut b,
            "var ac = new AbortController();\
             var r = new Request('/tree-commit-info?x=1', { signal: ac.signal, headers: { Accept: 'application/json' } });\
             var p = new Request(r, { method: 'post', body: 'a=1' });\
             [r.url.slice(-21), r.method, r.headers.get('accept'), r.signal === ac.signal, r.credentials,\
              p.method, p.headers.get('content-type'), r instanceof Request, typeof r.clone().text,\
              Object.prototype.toString.call(r)].join('|')"
        ),
        "\"/tree-commit-info?x=1|GET|application/json|true|same-origin|POST|text/plain;charset=UTF-8|true|function|[object Request]\""
    );
    assert_eq!(
        run(
            &mut b,
            "var errs = [];\
             try { new Request('/x', { method: 'GET', body: 'no' }); } catch (e) { errs.push(e.name); }\
             try { new Request('http://[bad'); } catch (e) { errs.push(e.name); }\
             try { new Response('x', { status: 99 }); } catch (e) { errs.push(e.name); }\
             try { Request('/x'); } catch (e) { errs.push(e.name); }\
             errs.join()"
        ),
        "\"TypeError,TypeError,RangeError,TypeError\""
    );
    // Response bodies read once; statics; a clone reads on its own.
    run(
        &mut b,
        "window.out = [];\
         var res = new Response('{\"a\":1}', { status: 201, headers: { 'X-A': 'b' } });\
         var copy = res.clone();\
         res.json().then(function (j) { out.push(j.a, res.bodyUsed, res.status, res.ok, res.headers.get('x-a'),\
           res.headers.get('content-type'), res instanceof Response); return copy.text(); })\
           .then(function (t) { out.push(t); return res.text(); })\
           .catch(function (e) { out.push(e.name);\
             var j = Response.json({ b: 2 }); out.push(j.headers.get('content-type'), Response.error().type,\
               Response.redirect('/to', 301).headers.get('location').slice(-3)); });",
    );
    assert_eq!(
        run(&mut b, "out.join('|')"),
        "\"1|true|201|true|b|text/plain;charset=UTF-8|true|{\\\"a\\\":1}|TypeError|application/json|error|/to\""
    );
}

/// github's <relative-time> renders into its shadow root with
/// `firstElementChild` / `replaceChildren`; it threw at the first, so the
/// commit times kept the server's date.
#[test]
fn parent_node_element_children_and_replace_children() {
    let mut b = page("<div id=d>a<b>1</b>c<i>2</i><!--x--></div>");
    assert_eq!(
        run(
            &mut b,
            "var d = document.getElementById('d');\
             var out = [d.firstElementChild.tagName, d.lastElementChild.tagName, d.childElementCount];\
             var keep = d.firstElementChild;\
             d.replaceChildren('t', keep, document.createElement('u'));\
             out.push(d.innerHTML, d.childElementCount);\
             var h = document.createElement('p'); var sr = h.attachShadow({ mode: 'open' });\
             out.push(sr.firstElementChild);\
             var span = document.createElement('span'); span.textContent = 'now';\
             sr.replaceChildren(span); out.push(sr.firstElementChild === span, sr.textContent);\
             var f = document.createDocumentFragment(); f.append('x', document.createElement('em'));\
             out.push(f.childElementCount, f.firstElementChild.tagName);\
             d.replaceChildren(); out.push(d.childNodes.length, keep.parentNode);\
             out.join()"
        ),
        "\"B,I,2,t<b>1</b><u></u>,2,,true,now,1,EM,0,\""
    );
}

/// daum's sticky header writes `el.style = "top:…"` (CSSOM PutForwards
/// to `cssText`); with no setter the strict-mode write threw.
#[test]
fn assigning_style_writes_css_text() {
    let mut b = page("<div id=d style='color: red'>x</div>");
    assert_eq!(
        run(
            &mut b,
            "'use strict'; var d = document.getElementById('d');\
             d.style = 'top: 3px; position: absolute'; var a = [d.style.top, d.style.color];\
             d.style = ''; a.push(d.getAttribute('style'), d.style.position); a.join()"
        ),
        "\"3px,,,\""
    );
}

// ---- 10차 1단계 (docs/compat-survey10.md A1–A5): the names community,
// video and map sites read first at startup.

#[test]
fn performance_timing_reads_like_a_first_visit() {
    // youtube / chzzk / twitch read `performance.timing.*` unguarded and
    // subtract `navigationStart`: every point that happened is the time
    // origin, the ones a first visit doesn't have are 0.
    let mut b = page("<html><body></body></html>");
    assert_eq!(
        run(
            &mut b,
            "var t = performance.timing, n = performance.navigation;\
             [t.navigationStart === Math.round(performance.timeOrigin),\
              t.responseStart - t.navigationStart, t.loadEventStart - t.navigationStart,\
              t.unloadEventStart, t.redirectEnd, t.secureConnectionStart,\
              t instanceof PerformanceTiming, JSON.parse(JSON.stringify(t)).domComplete === t.domComplete,\
              n.type, n.redirectCount, n.TYPE_RELOAD, PerformanceNavigation.TYPE_BACK_FORWARD,\
              performance.timing === t].join()"
        ),
        "\"true,0,0,0,0,0,true,true,0,0,1,2,true\""
    );
}

#[test]
fn message_channel_delivers_on_a_later_task_once_started() {
    // youtube's scheduler: post to one port, get a task on the other.
    // `onmessage` starts the port; `addEventListener` alone waits for
    // `start()`; the data is a clone; a closed port gets nothing.
    let mut b = page(
        "<html><body><script>\
           var log = [];\
           var c = new MessageChannel();\
           var sent = { n: 1 };\
           c.port1.onmessage = function (e) { log.push('a' + e.data.n + (e.data === sent)); };\
           c.port2.postMessage(sent);\
           c.port2.postMessage({ n: 2 });\
           log.push('sync');\
           var d = new MessageChannel();\
           d.port2.addEventListener('message', function (e) { log.push('b' + e.data); });\
           d.port1.postMessage('x');\
           var e = new MessageChannel();\
           e.port1.onmessage = function () { log.push('closed!'); };\
           e.port1.close();\
           e.port2.postMessage('y');\
           var errs = [];\
           try { MessageChannel(); } catch (err) { errs.push(err.name); }\
           try { c.port1.postMessage(); } catch (err) { errs.push(err.name); }\
         </script></body></html>",
    );
    frame(&mut b, 800, 600);
    assert_eq!(
        run(
            &mut b,
            "[log.join(' '), errs.join(), c.port1 instanceof MessagePort, c.port1 instanceof EventTarget].join('|')"
        ),
        "\"sync a1false a2false|TypeError,TypeError|true|true\""
    );
    run(&mut b, "d.port2.start()");
    frame(&mut b, 800, 600);
    assert_eq!(run(&mut b, "log.join(' ')"), "\"sync a1false a2false bx\"");
}

#[test]
fn message_channel_runs_the_handlers_microtasks_before_the_next_message() {
    // Codex on #55: a scheduler's handler queues a Promise reaction; it
    // must run before the next message task, as in browsers.
    let mut b = page(
        "<html><body><script>\
           var log = [];\
           var c = new MessageChannel();\
           c.port1.onmessage = function (e) {\
             log.push(e.data);\
             Promise.resolve().then(function () { log.push('m' + e.data); });\
           };\
           c.port2.postMessage(1); c.port2.postMessage(2); c.port2.postMessage(3);\
         </script></body></html>",
    );
    frame(&mut b, 800, 600);
    assert_eq!(run(&mut b, "log.join(' ')"), "\"1 m1 2 m2 3 m3\"");
}

#[test]
fn message_channel_delivery_ignores_a_page_promise_species() {
    // Codex on #55: a page (or polyfill) replacing the Promise species
    // must not stop the queued messages or run its own constructor.
    let mut b = page(
        "<html><body><script>\
           var log = [], speciesCalls = 0;\
           var Species = function () { speciesCalls++; throw new Error('species'); };\
           var Ctor = function () {};\
           Ctor[Symbol.species] = Species;\
           Object.defineProperty(Promise.prototype, 'constructor', { value: Ctor, configurable: true });\
           var c = new MessageChannel();\
           c.port1.onmessage = function (e) { log.push(e.data); };\
           c.port2.postMessage('a'); c.port2.postMessage('b');\
         </script></body></html>",
    );
    frame(&mut b, 800, 600);
    assert_eq!(
        run(&mut b, "log.join(' ') + '|' + speciesCalls"),
        "\"a b|0\""
    );
}

#[test]
fn class_list_replace_keeps_the_first_spot() {
    // dcinside calls `el.classList.replace(a, b)`.
    let mut b =
        page("<html><body><p id=p class='a b c b'></p><p id=q class='x a y'></p></body></html>");
    assert_eq!(
        run(
            &mut b,
            "var p = document.getElementById('p'), q = document.getElementById('q');\
             var r = [p.classList.replace('b', 'z'), p.className,\
                      q.classList.replace('y', 'x'), q.className,\
                      p.classList.replace('nope', 'w'), p.className];\
             var errs = [];\
             try { p.classList.replace('', 'k'); } catch (e) { errs.push(e.name); }\
             try { p.classList.replace('a', 'k k'); } catch (e) { errs.push(e.name); }\
             r.concat(errs).join('|')"
        ),
        "\"true|a z c|true|x a|false|a z c|SyntaxError|SyntaxError\""
    );
}

#[test]
fn document_scripts_is_a_live_iterable_collection() {
    // ruliweb: `for (const s of document.scripts)`.
    let mut b = page(
        "<html><head><script id=s1>var a = 1;</script></head>\
         <body><script id=s2>var b = 2;</script></body></html>",
    );
    assert_eq!(
        run(
            &mut b,
            "var ids = []; for (var s of document.scripts) ids.push(s.id);\
             var before = document.scripts.length;\
             document.body.appendChild(document.createElement('script'));\
             [ids.join(), before, document.scripts.length, document.scripts === document.scripts,\
              document.scripts instanceof HTMLCollection].join()"
        ),
        "\"s1,s2,2,3,true,true\""
    );
}

#[test]
fn drawing_and_xpath_names_exist_without_new_powers() {
    // twitch builds a `Path2D`, kakaomap reads `WebGLRenderingContext`,
    // google maps reads `XPathResult` constants. The names exist; there
    // is still no WebGL context and no XPath evaluation.
    let mut b = page("<html><body><canvas id=c></canvas></body></html>");
    assert_eq!(
        run(
            &mut b,
            "var c = document.getElementById('c'), ctx = c.getContext('2d');\
             var p = new Path2D(); p.moveTo(0, 0); p.lineTo(5, 5); p.rect(0, 0, 2, 2);\
             var q = new Path2D('M0 0 L1 1'); var r = new Path2D(p);\
             ctx.fill(p); ctx.stroke(q);\
             var errs = [];\
             try { new WebGLRenderingContext(); } catch (e) { errs.push(e.name); }\
             try { new XPathResult(); } catch (e) { errs.push(e.name); }\
             [ctx.isPointInPath(p, 1, 1), typeof WebGLRenderingContext, typeof WebGL2RenderingContext,\
              c.getContext('webgl'), c.getContext('webgl2'),\
              XPathResult.ORDERED_NODE_SNAPSHOT_TYPE, XPathResult.FIRST_ORDERED_NODE_TYPE,\
              typeof document.evaluate, errs.join(), r instanceof Path2D].join()"
        ),
        "\"true,function,function,,,7,9,undefined,TypeError,TypeError,true\""
    );
}

// ---- 10차 고침 묶음 (docs/compat-survey10.md) ------------------------------

#[test]
fn shady_dom_style_loop_over_character_data_kinds_runs_to_the_end() {
    // youtube's webcomponents polyfill: `Object.create(window[name].prototype)`
    // for all four CharacterData kinds; it threw at `CDATASection`.
    let mut browser = page(
        "<html><body><script>var out = [];\
         ['Text','Comment','CDATASection','ProcessingInstruction'].forEach(function (a) {\
           var b = window[a], c = Object.create(b.prototype);\
           out.push(a + ':' + (c instanceof CharacterData) + ':' + (b.name === a));\
         });\
         out.push(CDATASection.prototype instanceof Text);\
         out.push(document.createTextNode('x') instanceof CDATASection);\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut browser, "out.join(' ')"),
        "\"Text:true:true Comment:true:true CDATASection:true:true \
         ProcessingInstruction:true:true true false\""
    );
}

#[test]
fn page_reads_the_document_as_visible() {
    let mut browser = page(
        "<html><body><script>var v = [document.visibilityState, document.hidden,\
         document.visibilityState === 'visible' && !document.hidden ? 'shown' : 'background'];\
         </script></body></html>",
    );
    assert_eq!(run(&mut browser, "v.join(' ')"), "\"visible false shown\"");
}

#[test]
fn namespaced_attribute_methods_use_the_local_name() {
    // youtube's player: `setAttributeNS(XLINK, 'href', …)` on an SVG
    // `<use>` (it stopped there). The engine keeps only local names, as
    // its parser does for `xlink:href`; a custom element still hears it.
    let mut browser = page(
        "<html><body><svg><use id=\"u\"></use></svg><script>\
         var XL = 'http://www.w3.org/1999/xlink', u = document.getElementById('u'), out = [];\
         u.setAttributeNS(XL, 'xlink:href', '#a');\
         out.push(u.getAttribute('href'), u.getAttributeNS(XL, 'href'), u.hasAttributeNS(XL, 'href'));\
         u.setAttributeNS(null, 'data-k', 1);\
         out.push(u.getAttributeNS(null, 'data-k'));\
         u.removeAttributeNS(XL, 'href');\
         out.push(u.hasAttribute('href'), u.getAttributeNS(XL, 'href'));\
         customElements.define('x-a', class extends HTMLElement {\
           static get observedAttributes() { return ['title']; }\
           attributeChangedCallback(n, o, v) { out.push('cb:' + n + '=' + v); } });\
         var x = document.createElement('x-a'); x.setAttributeNS(null, 'title', 't');\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut browser, "out.join(' ')"),
        "\"#a #a true 1 false  cb:title=t\""
    );
}

#[test]
fn window_inherits_event_target_like_shady_dom_expects() {
    // youtube's Shady DOM polyfill saves `addEventListener` on
    // `EventTarget.prototype` and calls it back through `window` (s10-4):
    // the global inherits Window.prototype → EventTarget.prototype. A
    // listener added that way is the window's own, and the global's own
    // methods and bare-name lookups are as before.
    let mut browser = page(
        "<html><body><script>var out = [];\
         out.push(Object.getPrototypeOf(window) === Window.prototype,\
                  Object.getPrototypeOf(Window.prototype) === EventTarget.prototype,\
                  window instanceof EventTarget, window instanceof Window,\
                  window.constructor === Window);\
         EventTarget.prototype.__saved_add = EventTarget.prototype.addEventListener;\
         window.__saved_add('ping', function (e) { out.push('heard:' + e.type); });\
         window.dispatchEvent(new Event('ping'));\
         out.push(typeof window.hasOwnProperty, Object.prototype.hasOwnProperty.call(window, 'addEventListener'));\
         try { notDefinedAnywhere; } catch (e) { out.push(e.name); }\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut browser, "out.join(' ')"),
        "\"true true true true true heard:ping function true ReferenceError\""
    );
}

#[test]
fn animation_and_transition_events_are_constructible() {
    let mut browser = page(
        "<html><body><script>var a = new AnimationEvent('animationend', { animationName: 'x', bubbles: true });\
         var t = new TransitionEvent('transitionend', { propertyName: 'opacity' });\
         var out = [a instanceof Event, a.type, a.animationName, a.bubbles, t.propertyName];\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut browser, "out.join(' ')"),
        "\"true animationend x true opacity\""
    );
}

#[test]
fn element_load_events_stop_at_document_and_never_reach_window() {
    // DOM "get the parent" of a document is null for `load` (10차 트위치
    // 고침, s10-5a): a window capture `load` listener that re-adds itself
    // on every load stays one listener, as in Chrome. Other events — and
    // `document.dispatchEvent` of other types — still reach window.
    let mut browser = page(
        "<html><body><img id=\"i\"><script>var out = [], calls = 0;\
         window.addEventListener('load', function () { calls++; }, true);\
         document.addEventListener('load', function () { out.push('doc-capture'); }, true);\
         window.addEventListener('ping', function () { out.push('win-ping'); }, true);\
         var img = document.getElementById('i');\
         img.dispatchEvent(new Event('load'));\
         img.dispatchEvent(new Event('ping'));\
         document.dispatchEvent(new Event('load'));\
         out.push('calls:' + calls);\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut browser, "out.join(' ')"),
        "\"doc-capture win-ping doc-capture calls:0\""
    );
}

#[test]
fn dom_members_live_on_node_and_element_prototypes() {
    // youtube's Shady DOM (s10-5): it saves `Element.prototype.matches`
    // (or `webkitMatchesSelector`) and `Node.prototype.removeChild`, then
    // patches `Node.prototype` and calls the saved originals with `.call`.
    // Elements see the patch, and every member is still the same one.
    let mut browser = page(
        "<html><body><div id=\"a\" class=\"k\"><span id=\"b\"></span></div><script>var out = [];\
         var a = document.getElementById('a'), b = document.getElementById('b');\
         var na = Element.prototype.matches || Element.prototype.webkitMatchesSelector;\
         out.push(typeof na, na.call(a, '.k'), Element.prototype.webkitMatchesSelector === Element.prototype.matches);\
         var m = Node.prototype.removeChild, seen = [];\
         Node.prototype.removeChild = function (c) { seen.push(c.id); return m.call(this, c); };\
         a.removeChild(b);\
         out.push(seen.join(), a.children.length, b.parentNode === null);\
         out.push(Object.prototype.hasOwnProperty.call(HTMLElement.prototype, 'removeChild'),\
                  typeof Node.prototype.insertBefore, typeof Node.prototype.appendChild,\
                  typeof Element.prototype.querySelector, typeof Element.prototype.setAttribute,\
                  a.querySelector('span') === null, a.getAttribute('id'), a.className);\
         var t = document.createTextNode('x'); a.appendChild(t); out.push(a.textContent, t.nodeName);\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut browser, "out.join(' ')"),
        "\"function true true b 0 true false function function function function true a k x #text\""
    );
}

#[test]
fn an_upgrading_constructor_can_make_other_custom_elements() {
    // youtube's Polymer `dom-if` (s10-5): a constructor that, after its
    // `super()`, makes another kind of custom element got "the custom
    // element is already constructed" — the engine kept one construction
    // stack for every definition. HTML keeps one per definition.
    let mut browser = page(
        "<html><body><script>var out = [];\
         customElements.define('x-inner', class extends HTMLElement {\
           constructor() { super(); out.push('inner'); } });\
         customElements.define('x-outer', class extends HTMLElement {\
           constructor() { super();\
             var a = document.createElement('x-inner'); var b = new (customElements.get('x-inner'))();\
             out.push('outer', a.localName, b instanceof HTMLElement); } });\
         </script><x-outer id=\"o\"></x-outer><script>\
         out.push(document.getElementById('o') instanceof customElements.get('x-outer'));\
         </script></body></html>",
    );
    assert_eq!(
        run(&mut browser, "out.join(' ')"),
        "\"inner inner outer x-inner true true\""
    );
    assert!(console_errors(&browser).is_empty());
}

#[test]
fn xhr_with_credentials_lets_jquery_reach_another_site() {
    // ruliweb's jQuery ajax failed "No Transport": jQuery sends to another
    // domain only when `"withCredentials" in xhr`. The flag is kept and
    // checked as XHR says (settable before `send()` only), and it sends no
    // cookie: the engine sends none with any request.
    let (port, server) = record_requests(1);
    let mut b = page_with_scripts(
        &format!(
            "<html><body><script src=\"jquery.js\"></script><script>\
               var x = new XMLHttpRequest(), log = ['withCredentials' in x, x.withCredentials];\
               x.withCredentials = 1; log.push(x.withCredentials);\
               log.push($.support.cors);\
               var result = 'pending';\
               $.ajax({{ url: 'http://127.0.0.1:{port}/data', xhrFields: {{ withCredentials: true }},\
                 success: function (d) {{ result = d; }},\
                 error: function (j, s, e) {{ result = 'err:' + s + ':' + e; }} }});\
               var y = new XMLHttpRequest(); y.open('GET', 'http://127.0.0.1:{port}/never'); \
               y.abort();\
             </script></body></html>"
        ),
        &[("jquery.js", JQUERY_3_7_1)],
    );
    let requests = server.join().unwrap();
    b.js.drain_pending_jobs();
    assert_eq!(
        run(&mut b, "log.join() + '|' + result"),
        "\"true,false,true,true|ok\""
    );
    let (head, _) = split_request(&requests[0]);
    assert!(header(&head, "cookie").is_none(), "{head:?}");
    // Once sent, the flag no longer changes (XHR: InvalidStateError).
    assert_eq!(
        run(
            &mut b,
            "var z = new XMLHttpRequest(); z.open('GET', 'http://127.0.0.1:1/'); z.send();\
             var e1; try { z.withCredentials = true; } catch (e) { e1 = e.name; } e1 + ',' + z.withCredentials"
        ),
        "\"InvalidStateError,false\""
    );
}

/// What a `<select>` and its options say, and what a script chooses, as
/// Chrome 143 does it.
#[test]
fn a_select_says_what_is_chosen() {
    let mut b = page(
        "<form id=f><select id=s name=s><option value=a>A</option><optgroup label=g>\
         <option>  two\n words </option></optgroup><option value=c selected>C</option></select>\
         <select id=d name=d><option disabled>pick</option><option value=1>one</option></select>\
         <select id=m name=m multiple><option selected>x</option><option>y</option>\
         <option selected>z</option></select><select id=l name=l size=3><option>q</option></select></form>",
    );
    let say = "function say(s) { var o = []; for (var i = 0; i < s.options.length; i++) \
               o.push(s.options[i].value + (s.options[i].selected ? '*' : '')); \
               return [s.value, s.selectedIndex, o.join(','), s.querySelectorAll(':checked').length].join('|'); }\
               var s = document.getElementById('s'), d = document.getElementById('d'),\
               m = document.getElementById('m'), l = document.getElementById('l');\
               function sent() { return [...new FormData(document.getElementById('f'))].join('&'); }";
    run(&mut b, say);
    let mut says = |source: &str| run(&mut b, source).trim_matches('"').to_string();
    assert_eq!(says("say(s)"), "c|2|a,two words,c*|1");
    assert_eq!(says("say(d)"), "1|1|pick,1*|1");
    assert_eq!(says("say(m)"), "x|0|x*,y,z*|2");
    assert_eq!(says("say(l)"), "|-1|q|0");
    assert_eq!(says("sent()"), "s,c&d,1&m,x&m,z");
    // By value, by number, by option; one that isn't there leaves nothing.
    assert_eq!(
        says("s.value = 'two words'; say(s)"),
        "two words|1|a,two words*,c|1"
    );
    assert_eq!(says("s.selectedIndex = 0; say(s)"), "a|0|a*,two words,c|1");
    assert_eq!(
        says("s.value = 'none'; say(s) + sent()"),
        "|-1|a,two words,c|0d,1&m,x&m,z"
    );
    assert_eq!(
        says("s.options[2].selected = true; say(s)"),
        "c|2|a,two words,c*|1"
    );
    assert_eq!(
        says("s.options[2].selected = false; say(s)"),
        "a|0|a*,two words,c|1"
    );
    assert_eq!(
        says("m.options[1].selected = true; say(m)"),
        "x|0|x*,y*,z*|3"
    );
    assert_eq!(says("m.value = 'y'; say(m)"), "y|1|x,y*,z|1");
    assert_eq!(
        says("[...m.selectedOptions].map(function (o) { return o.index + o.text; }).join()"),
        "1y"
    );
    assert_eq!(
        says(
            "[s.type, m.type, l.size, s.length, s[1].text, s.item(0).label, s.options === s.options, \
              s[0].form.id, 1 in s, 9 in s, s[1] instanceof HTMLOptionElement].join()"
        ),
        "select-one,select-multiple,3,3,two words,A,true,f,true,false,true"
    );
}

#[test]
fn a_script_fills_a_select() {
    let mut b = page("<html><body><select id=s><option>old</option></select>");
    let mut says = |source: &str| run(&mut b, source).trim_matches('"').to_string();
    says(
        "var s = document.getElementById('s'); function say() { return [s.length, s.value, \
         Array.from(s.options, function (o) { return o.text + '=' + o.value; })].join('|'); }",
    );
    assert_eq!(
        says(
            "s.options.length = 0; s.add(new Option('One', 1)); s.options[1] = new Option('Two', 2, true, true); say()"
        ),
        "2|2|One=1,Two=2"
    );
    assert_eq!(
        says("s.add(new Option('Zero', 0), 0); s.add(new Option('Last'), null); say()"),
        "4|2|Zero=0,One=1,Two=2,Last=Last"
    );
    assert_eq!(
        says("s.remove(0); s.options.remove(0); s.options[1] = null; say()"),
        "1|2|Two=2"
    );
    assert_eq!(
        says("s.options[0] = new Option('New', 'n'); s.length = 2; say()"),
        "2|n|New=n,="
    );
    // By id or name; an option of another select is no place to add one.
    assert_eq!(
        says(
            "s.options[0].id = 'first'; var t = document.createElement('select'); t.add(new Option('T')); var e = '';\
             try { s.add(new Option('X'), t.options[0]); } catch (x) { e = x.name; }\
             [s.options.first === s[0], 'nobody' in s.options, e, t.length, s.length].join()"
        ),
        "true,false,NotFoundError,1,2"
    );
    // Nothing chosen, until an option comes: that one gone again, still not.
    assert_eq!(
        says(
            "s.selectedIndex = -1; var v = [s.value]; s.add(new Option('B', 'b')); v.push(s.value); s.remove(2); v.push(s.value); v.join()"
        ),
        ",n,n"
    );
    assert_eq!(
        says("s.remove(); String(document.getElementById('s'))"),
        "null"
    );
}

#[test]
fn a_place_in_a_select_is_whatever_reads_as_a_number() {
    let mut b = page(
        "<html><body><select id=s><optgroup id=g><option>a</option></optgroup><option>b</option></select><p id=p>",
    );
    let source = "var s = document.getElementById('s');
        function at(place) { s.add(new Option('x'), place); var i = s.options; \
            i = Array.from(i).findIndex(function (o) { return o.text === 'x'; }); s.remove(i); return i; }
        function fails(what) { try { what(); return 'no'; } catch (e) { return e.name; } }
        [at('0'), at('1'), at(1.9), at(true), at('z'), at(-1), at(7), at(null), at(s.options[1]),
         at(document.getElementById('g')),
         fails(function () { s.add(document.getElementById('p')); }), fails(function () { s.add('a'); }),
         fails(function () { s.options[0] = 'a'; }), s.length].join()";
    assert_eq!(
        run(&mut b, source),
        "\"0,1,1,1,0,2,2,2,1,0,TypeError,TypeError,TypeError,2\""
    );
}

/// Each step used to list all the options.
#[test]
fn a_long_select_is_filled_read_and_emptied_option_by_option() {
    let mut b = page("<html><body><select id=s></select>");
    let start = std::time::Instant::now();
    let source = "var s = document.getElementById('s'), n = 4000, last = '';
        for (var i = 0; i < n; i++) s.options[s.options.length] = new Option('o' + i, i);
        for (i = 0; i < n; i++) if (s.options[i].index === i) last = s[i].text;
        s.selectedIndex = n - 1; var v = [last, s.value, s.selectedIndex, s.length];
        s.options.length = 0; v.push(s.length, s.selectedIndex); v.join()";
    assert_eq!(run(&mut b, source), "\"o3999,3999,3999,4000,0,-1\"");
    // (3 s alone and 5 beside other tests.)
    let took = start.elapsed();
    assert!(took.as_secs() < 12, "{took:?}");
}

/// A `<textarea>` holds the text it came with until something else is put
/// or typed there.
#[test]
fn a_textarea_starts_with_its_text() {
    let mut b = page("<textarea id=t>first\nline</textarea>");
    assert_eq!(
        run(
            &mut b,
            "var t = document.getElementById('t'); [t.value, t.defaultValue, t.textLength, t.type].join('|')"
        ),
        "\"first\\nline|first\\nline|10|textarea\""
    );
    assert_eq!(
        run(
            &mut b,
            "t.defaultValue = 'second'; var v = t.value; t.value = 'mine'; t.textContent = 'third'; [v, t.value, t.defaultValue].join('|')"
        ),
        "\"second|mine|third\""
    );
}

#[test]
fn jquery_reads_and_sets_a_select() {
    let mut b = page_with_scripts(
        "<html><body><script src=jquery.js></script><select id=s><option value=a>A</option><option value=b>B</option></select>\
         <select id=m multiple><option>x</option><option>y</option></select><textarea id=t>text</textarea>",
        &[("jquery.js", JQUERY_3_7_1)],
    );
    assert_eq!(
        run(
            &mut b,
            "var o = [$('#s').val(), $('#s').val('b').val(), $('#s option:selected').text(),\
             $('#m').val(['x', 'y']).val().join('+'), $('#t').val(), $('#s').val('none').val(), $('#s')[0].selectedIndex];\
             $('#s').empty().append($('<option>', { value: 9, text: 'nine' })); o.push($('#s').val()); o.join()"
        ),
        "\"a,b,B,x+y,text,,-1,9\""
    );
}

// ---- 전수 점검 5번 묶음: 입력칸과 문서 구조 -----------------------------------

#[test]
fn a_form_sends_the_controls_that_name_it() {
    let mut b = page(
        "<html><body><input name=before form=f value=1>
         <form id=f><input name=in value=2><input name=other form=g value=3>
           <textarea name=t>4</textarea></form>
         <select name=after form=f><option>5</select><button form=f name=go value=6>Go</button>
         <form id=g></form>",
    );
    let entries = "(f, s) => [...new FormData(f, s)].map(e => e.join('=')).join()";
    let all = format!(
        "var all = {entries}, by = i => document.getElementById(i);
         all(by('f')) + '|' + all(by('f'), document.querySelector('button')) + '|' + all(by('g'))"
    );
    assert_eq!(
        run(&mut b, &all),
        "\"before=1,in=2,t=4,after=5|before=1,in=2,t=4,after=5,go=6|other=3\""
    );
    // One that is in no document yet.
    let apart = "var n = document.createElement('div');
        n.innerHTML = '<form><p><input name=a value=1></p></form><input name=b value=2>';
        all(n.firstChild)";
    assert_eq!(run(&mut b, apart), "\"a=1\"");
    // Radios go together by the form each is of, wherever it is.
    let mut b = page(
        "<html><body><form id=f><input type=radio id=lost name=x form=none checked></form>
         <input type=radio id=named name=x form=f checked><input type=radio id=free name=x>",
    );
    let radios = "document.getElementById('free').click();
        ['lost', 'named', 'free'].map(i => document.getElementById(i).checked).join()";
    assert_eq!(run(&mut b, radios), "\"false,true,true\"");
}

#[test]
fn scope_is_the_element_that_is_asked() {
    let mut b =
        page("<html><body><div id=a class=x><p>1</p><div class=x><p>2</p></div></div><p>3</p>");
    let source = "var a = document.getElementById('a'), q = (n, s) => n.querySelectorAll(s).length;
        [q(a, ':scope > p'), q(a, ':scope p'), q(a, ':scope'), a.matches(':scope'),
         a.firstChild.closest(':scope > p') === null, a.querySelector(':scope > .x > p').textContent,
         q(document, ':scope > body'),
         document.querySelector(':scope').tagName].join()";
    assert_eq!(run(&mut b, source), "\"1,2,0,true,true,2,1,HTML\"");
}

#[test]
fn half_an_emoji_is_text_too() {
    // (Text cut at a number of characters, in the middle of one.)
    let mut b = page("<html><body><p id=p>x</p><input id=i>");
    let source = "var p = document.getElementById('p'), i = document.getElementById('i');
        var cut = 'a\\u{1F600}'.slice(0, 2), out = [];
        p.textContent = cut; out.push(p.textContent);
        p.firstChild.data = cut + 'b'; out.push(p.textContent);
        p.append(cut, document.createTextNode(cut), document.createComment(cut));
        out.push(p.textContent);
        p.innerHTML = '<b>' + cut + '</b>'; out.push(p.textContent);
        p.title = cut; out.push(p.title); p.setAttribute('data-a', cut); out.push(p.dataset.a);
        i.value = cut; out.push(i.value); p.insertAdjacentHTML('beforeend', cut);
        out.push(p.textContent);
        out.push(CSS.supports('content', cut));
        out.push(new URLSearchParams([['q', cut]]) == 'q=a%EF%BF%BD', new URL('/' + cut, 'http://a.test').pathname);
        out.join().replaceAll('\\ufffd', '?')";
    assert_eq!(
        run(&mut b, source),
        "\"a?,a?b,a?ba?a?,a?,a?,a?,a?,a?a?,false,true,/a%EF%BF%BD\""
    );
}

fn type_into(browser: &mut BrowserState, id: &str, typed: &str, backspace: bool) -> String {
    let id = element_by_id(browser, id);
    browser.address_bar_focused = false;
    browser.focused_node = Some(id);
    let input = input::WindowInput {
        typed: typed.into(),
        backspace_pressed: backspace,
        ..Default::default()
    };
    browser.display_list(800, 600, &input);
    let document = browser.parsed_document.borrow();
    document.control_value(id)
}

#[test]
fn a_field_takes_no_more_than_it_says() {
    let mut b = page(
        "<html><body><script>var inputs = 0;
           document.addEventListener('input', () => { inputs++; });</script>
         <input id=ro readonly value=abc><textarea id=ta readonly>abc</textarea>
         <input id=four maxlength=4 value=ab><input id=long maxlength=2 value=abcd>
         <input id=odd maxlength=-1><input id=emoji maxlength=3>",
    );
    assert_eq!(type_into(&mut b, "ro", "x", true), "abc");
    assert_eq!(type_into(&mut b, "ta", "x", true), "abc");
    assert_eq!(run(&mut b, "inputs"), "0");
    assert_eq!(type_into(&mut b, "four", "cdef", false), "abcd");
    assert_eq!(run(&mut b, "inputs"), "2");
    // One that a script made too long can only get shorter.
    assert_eq!(type_into(&mut b, "long", "x", false), "abcd");
    assert_eq!(type_into(&mut b, "long", "", true), "abc");
    assert_eq!(type_into(&mut b, "odd", "abc", false), "abc");
    // (Counted as scripts count: an emoji is two.)
    assert_eq!(type_into(&mut b, "emoji", "😀😀", false), "😀");
}

#[test]
fn keys_that_come_together_go_where_the_focus_goes() {
    // A code of four digits in as many fields, pasted or typed faster than
    // frames come.
    let mut b = page(
        "<html><body><input id=a maxlength=1><input id=b maxlength=1><input id=c maxlength=1>
         <input id=d maxlength=1><script>
         var all = [...document.querySelectorAll('input')];
         all.forEach((field, n) => field.addEventListener('input', () => {
           if (field.value && all[n + 1]) all[n + 1].focus();
         }));</script>",
    );
    type_into(&mut b, "a", "1234", false);
    assert_eq!(
        run(&mut b, "all.map(f => f.value).join('|')"),
        "\"1|2|3|4\""
    );
    assert_eq!(run(&mut b, "document.activeElement.id"), "\"d\"");
}

#[test]
fn a_node_iterator_goes_on_past_what_was_taken_out() {
    // (Sanitizers take out the node they are at, and the next ones were not
    // looked at any more.)
    let mut b = page(
        "<html><body><div id=r><i>1</i><script type=x>2</script><u><b>3</b><s>4</s></u><p>5</p></div>",
    );
    let source = "var r = document.getElementById('r'), seen = [], n;
        var it = document.createNodeIterator(r, NodeFilter.SHOW_ELEMENT);
        while ((n = it.nextNode())) {
          seen.push(n.tagName);
          if (n.tagName === 'SCRIPT') n.remove();
          // What was in it, after it (DOMPurify).
          if (n.tagName === 'U') {
            while (n.lastChild) n.parentNode.insertBefore(n.lastChild, n.nextSibling);
            n.remove();
          }
        }
        var back = []; while ((n = it.previousNode())) back.push(n.tagName);
        r.innerHTML = '<a><b></b></a><i></i>'; it = document.createNodeIterator(r, 1);
        it.nextNode(); it.nextNode(); it.nextNode(); r.firstChild.remove();
        [seen.join(''), back.join(''), it.referenceNode.id, it.nextNode().tagName, r.innerHTML].join()";
    assert_eq!(
        run(&mut b, source),
        "\"DIVISCRIPTUBSP,PSBIDIV,r,I,<i></i>\""
    );
    // Emptied, moved and replaced, and before the node that goes.
    let places = "var p = n => it.referenceNode.nodeName + (it.pointerBeforeReferenceNode ? '<' : '>');
        var start = (steps, back) => { r.innerHTML = '<a><b></b></a><i><u></u></i><s></s>';
          it = document.createNodeIterator(r, 1);
          for (n = 0; n < steps; n++) it.nextNode(); for (n = 0; n < back; n++) it.previousNode(); };
        var out = [];
        start(3, 0); r.textContent = ''; out.push(p());
        start(5, 0); r.textContent = 'x'; out.push(p());
        it = document.createNodeIterator(r, 5); it.nextNode(); it.nextNode();
        r.innerHTML = '<a></a><b></b>'; for (n = 0; n < 2; n++) it.nextNode(); r.textContent = 'y';
        out.push(p(), it.nextNode().data);
        start(5, 0); r.insertBefore(r.children[1], r.firstChild); out.push(p(), it.nextNode().nodeName);
        start(4, 0); r.replaceChild(document.createElement('q'), r.children[1]); out.push(p(), it.nextNode().nodeName);
        start(3, 1); r.firstChild.firstChild.remove(); out.push(p());
        start(6, 1); r.lastChild.remove(); out.push(p());
        start(3, 0); it.root.remove(); out.push(p());
        // Only the last few are followed.
        var many = []; r.innerHTML = '<a></a><b></b>';
        for (n = 0; n < 40; n++) { var one = document.createNodeIterator(r, 1); one.nextNode(); one.nextNode(); many.push(one); }
        r.firstChild.remove(); out.push(many[39].nextNode().nodeName, many[0].referenceNode.nodeName);
        out.join()";
    assert_eq!(
        run(&mut b, places),
        "\"DIV>,DIV>,DIV>,y,B>,S,B>,Q,I<,U>,B>,B,A\""
    );
}

#[test]
fn the_text_of_a_long_range_is_read_once_through() {
    let mut b = page("<html><body><div id=d>");
    let started = std::time::Instant::now();
    let source = "var d = document.getElementById('d'), n = 3000;
        for (var i = 0; i < n; i++) { var p = document.createElement('p'); p.textContent = 'ab'; d.append(p); }
        var r = document.createRange(); r.setStart(d.firstChild.firstChild, 1);
        r.setEnd(d.lastChild.firstChild, 1); var t = r.toString();
        [t.length, t.slice(0, 3)].join()";
    assert_eq!(run(&mut b, source), "\"5998,bab\"");
    let took = started.elapsed();
    assert!(took.as_secs() < 5, "{took:?}");
}

#[test]
fn a_row_of_a_table_is_around_its_cells_and_shows_a_new_background() {
    let mut browser = page(
        "<html><head><style>body { margin: 0 } table { border-spacing: 2px }\
         td { width: 20px; height: 10px } .on { background: red }</style></head>\
         <body><table><tr id=a><td>a</td><td>b</td></tr><tr id=b><td>c</td></tr></table></body></html>",
    );
    browser.display_list(200, 100, &Default::default());
    let rect = "var r = document.getElementById('b').getBoundingClientRect();\
                [r.x, r.y, r.width, r.height].join()";
    assert_eq!(run(&mut browser, rect), "\"2,14,42,10\"");
    let red = |browser: &mut BrowserState| {
        let frame = browser.display_list(200, 100, &Default::default());
        let mut reds = 0;
        render::walk_commands(&frame, &mut |command| {
            if let render::DisplayCommand::SolidRect(color, _) = command
                && (color.r, color.g, color.b) == (255, 0, 0)
            {
                reds += 1;
            }
        });
        reds
    };
    assert_eq!(red(&mut browser), 0);
    run(
        &mut browser,
        "document.getElementById('a').className = 'on'; ''",
    );
    assert_eq!(red(&mut browser), 2);
    run(
        &mut browser,
        "document.getElementById('a').className = ''; ''",
    );
    assert_eq!(red(&mut browser), 0);
}

// ---- 전수 점검 5번 묶음: 스크립트 기능 -----------------------------------

#[test]
fn an_inline_style_is_changed_one_declaration_at_a_time() {
    let mut b = page(
        "<html><body><p id=p style=\"background: url(data:image/png;base64,AA==); margin-top: 5px\">",
    );
    let source = "var s = document.getElementById('p').style, out = [];
        s.color = 'red'; out.push(s.cssText);
        // Short for another: the last one wins, and takes what it is all of.
        s.margin = '0px'; out.push(s.cssText);
        s.marginTop = '3px'; s.margin = '1px'; out.push(s.cssText);
        s.cssText = 'margin-top: 1px; margin: 2px; color: red'; s.marginTop = '9px'; out.push(s.cssText);
        s.color = 'blue'; out.push(s.cssText);
        s.margin = ''; out.push(s.cssText);
        s.color = 'red; margin: 1px'; out.push(s.cssText);
        s.cssText = 'margin-top: 5px; font-family: A/**/B'; s.margin = 'nonsense'; out.push(s.cssText);
        s.cssText = 'border-collapse: collapse; border-top-color: red'; s.border = '0'; out.push(s.cssText);
        // A custom property has its own case, and may be empty.
        s.cssText = '--No:/**/; --Yes: 3px; width: var(--No, 10px); height: var(--Yes)';
        var is = getComputedStyle(document.getElementById('p')), all = () => [is.width === '10px', is.height].join(), was = all();
        s.color = 'red'; out.push(s.cssText, was === all(), was);
        // What is surely no value of a shorthand changes nothing; what the
        // engine doesn't know may be one.
        s.cssText = 'margin-top: 3px;'; s.margin = 5; s.margin = 'var(x)'; out.push(s.cssText);
        s.cssText = 'text-decoration: none'; s.textDecoration = 'underline dotted red'; out.push(s.cssText);
        // A value is closed as it is set, and is one.
        s.cssText = ''; s.transform = 'translate(10px'; s.color = 'red'; s.color = ';width: 1px'; s.color = 'blue;'; out.push(s.cssText);
        s.cssText = 'margin: 0; margin-inline: 5px'; s.margin = '9px'; out.push(s.cssText);
        // The names of one property are one.
        s.cssText = ''; s.webkitTransform = s.transform = 'scale(2)'; s.webkitTransform += ' scale(3)'; out.push(s.cssText, s.transform);
        // Where the engine can't tell, what was there stays below.
        s.cssText = 'background-color: red; margin-top: 1px';
        s.background = '#undefined'; s.background = '#undefined2'; s.margin = s.background = undefined; out.push(s.cssText, is.backgroundColor);
        // What an attribute leaves open is closed once.
        document.getElementById('p').setAttribute('style', 'background-image: url(a.png');
        s.left = '1px'; s.left = '2px'; out.push(s.cssText, s.left);
        out.join('|')";
    assert_eq!(
        run(&mut b, source),
        "\"background: url(data:image/png;base64,AA==); margin-top: 5px; color: red|\
         background: url(data:image/png;base64,AA==); color: red; margin: 0px|\
         background: url(data:image/png;base64,AA==); color: red; margin: 1px|\
         margin: 2px; color: red; margin-top: 9px|margin: 2px; color: blue; margin-top: 9px|\
         color: blue|color: blue|margin-top: 5px; font-family: A/**/B|border-collapse: collapse; border: 0|\
         --No: ; --Yes: 3px; width: var(--No, 10px); height: var(--Yes); color: red|true|false,3px|\
         margin-top: 3px|text-decoration: underline dotted red|transform: translate(10px); color: red|margin: 9px|\
         transform: scale(2) scale(3)|scale(2) scale(3)|\
         background-color: red; margin-top: 1px; background: #undefined2|rgb(255, 0, 0)|\
         background-image: url(a.png); left: 2px|2px\""
    );
}

#[test]
fn a_log_line_never_throws_and_is_only_so_long() {
    let mut b = page("<html><body>");
    let source = "var bad = { toString() { throw 1; } }, n = Object.create(null);
        console.log(n, bad, Symbol('s')); console.count(n); console.error('x'.repeat(50000)); console.time(n); console.timeEnd(n);
        setTimeout(() => { throw n; }, 0); 'on'";
    assert_eq!(run(&mut b, source), "\"on\"");
    b.display_list(800, 600, &input::WindowInput::default());
    let lines: Vec<String> =
        b.js.take_console_messages()
            .into_iter()
            .map(|line| line.text)
            .collect();
    assert_eq!(lines[0], "[object Object] [object Object] Symbol(s)");
    assert_eq!(lines[1], "[object Object]: 1");
    assert!(lines[2].len() < 10_100 && lines[2].ends_with("(40000 more bytes)"));
    assert!(lines[3].contains("[object Object]"), "{}", lines[3]);
}

#[test]
fn a_file_reader_reads_a_blob() {
    let mut b = page(
        "<html><body><script>
           var out = [], blob = new Blob(['\u{feff}가나'], { type: 'text/x' });
           function read(how, ...more) { return new Promise(done => {
             var r = new FileReader(), seen = [r.readyState];
             r.onload = e => seen.push(e.target === r, r.readyState);
             r.addEventListener('loadend', e => { done(seen.concat(e.loaded).join(' ')); out.push(r.result); });
             r[how](blob, ...more); seen.push(r.readyState, r.result); }); }
           Promise.all([read('readAsText'), read('readAsText', 'utf-8'), read('readAsDataURL'), read('readAsArrayBuffer'), read('readAsBinaryString')])
             .then(all => { out.push(new Set(all).size, all[0]); });
           // (Stopped before it began, and not a Blob.)
           var none = new FileReader(), told = [];
           none.onabort = none.onload = none.onloadend = e => told.push(e.type);
           none.readAsText(blob); none.abort(); none.abort();
           try { none.readAsText('x'); } catch (e) { told.push(e.name); }
         </script>",
    );
    for _ in 0..3 {
        b.js.drain_pending_jobs();
    }
    assert_eq!(
        run(
            &mut b,
            "out[3] = [...new Uint8Array(out[3])].join(' '); out[4] = out[4].length; out.concat(told, none.error.name).join('|')"
        ),
        "\"가나|가나|data:text/x;base64,77u/6rCA64KY|239 187 191 234 176 128 235 130 152|9|1|0 1  true 2 9|abort|loadend|TypeError|AbortError\""
    );
}

#[test]
fn a_request_object_sends_its_bytes_as_they_are() {
    let (port, server) = record_requests(2);
    let b = page(&format!(
        "<html><body><script>
           var bytes = new Uint8Array([0, 255, 128, 10]);
           var r = new Request('http://127.0.0.1:{port}/log', {{ method: 'POST', body: new Blob([bytes], {{ type: 'x/a' }}) }});
           fetch(r.clone()); fetch(new Request(r, {{ headers: {{ 'X-Second': '1' }} }}), {{}});
         </script>"
    ));
    for request in server.join().unwrap() {
        assert_eq!(split_request(&request).1, [0, 255, 128, 10]);
    }
    drop(b);
}

#[test]
fn a_page_s_own_stream_is_the_body_of_a_response() {
    let mut b = page(
        "<html><body><script>var out = [], n = 0;
           var said = '{\"a\":\"가\"}', bytes = new TextEncoder().encode(said);
           var source = () => new ReadableStream({ pull(c) {
             // A character in two halves.
             if (n++ % 2) { c.enqueue(bytes.slice(7)); c.close(); } else c.enqueue(bytes.slice(0, 7)); } });
           var r = new Response(source());
           r.text().then(t => { out.push(t === said, r.bodyUsed);
             return new Response(source()).json(); }).then(j => { out.push(j.a);
             return new Response(new ReadableStream({ start(c) { c.enqueue('text'); } })).text();
           }).catch(e => { out.push(e.name); });
           var s = new ReadableStream({ start(c) { c.enqueue(bytes); } }), two = [new Response(s), new Response(s)], reader = s.getReader();
           reader.read(); reader.releaseLock(); out.push(two[0].bodyUsed, two[1].bodyUsed);
           // (What only looks like bytes fails; it doesn't wait forever.)
           var fake = 'waits';
           new Response(new ReadableStream({ start(c) { c.enqueue(Object.create(Uint8Array.prototype)); } })).text().catch(e => { fake = e.name; });
           // (Nor does what the page did to promises since.)
           var late = new Response(new ReadableStream({ start(c) { c.enqueue(new TextEncoder().encode('ok')); c.close(); } }));
           var was = Object.getOwnPropertyDescriptor(Promise.prototype, 'constructor');
           Object.defineProperty(Promise.prototype, 'constructor', { get() { throw 1; }, configurable: true });
           try { var text = late.text(); } finally { Object.defineProperty(Promise.prototype, 'constructor', was); }
           text.then(t => { late = t + text.hasOwnProperty('constructor'); });
           var taken = source(); taken.getReader();
           try { new Response(taken); out.push('no'); } catch (e) { out.push(e.name); }
           // How pages find out that no stream can be sent.
           var duplex = false, asked = new Request('', { body: new ReadableStream(), method: 'POST', get duplex() { duplex = true; return 'half'; } });
           out.push(duplex && !asked.headers.has('Content-Type'));
           var unsent = [];
           for (var f of [() => fetch(asked.clone()), () => fetch(asked), () => fetch('/', { method: 'POST', body: source() })])
             f().catch(e => unsent.push(e.name));
         </script>",
    );
    b.js.drain_pending_jobs();
    assert_eq!(
        run(&mut b, "out.push(late, fake, ...unsent), out.join()"),
        "\"true,true,TypeError,false,true,true,가,TypeError,okfalse,TypeError,TypeError,TypeError,TypeError\""
    );
}

#[test]
fn an_xhr_answers_in_the_type_it_was_asked_for() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut asked = [0; 2048];
            let read = std::io::Read::read(&mut stream, &mut asked).unwrap();
            let body: &[u8] = match &asked[..read.min(6)] {
                b"GET /b" => &[0, 255, 65, 10],
                b"GET /j" => "{\"v\":\"한\"}".as_bytes(),
                b"GET /m" => "\u{feff}{\"v\":1}".as_bytes(),
                _ => b"<p>not json</p>",
            };
            let kind = match &asked[..read.min(6)] {
                b"GET /h" => "Text/HTML; charset=utf-8",
                b"GET /x" => "image/svg+xml",
                _ => "x/y",
            };
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            std::io::Write::write_all(&mut stream, &[head.as_bytes(), body].concat()).unwrap();
        }
    });
    let mut b = page(&format!(
        "<html><body><script>
           var all = [], first = r => r.body.getReader().read().then(x => {{ all.push([...x.value].slice(0, 4).join(' ')); }});
           for (var path of ['m', 'b', 'j']) fetch('http://127.0.0.1:{port}/' + path).then(r => {{ first(r.clone()); return first(r); }});
           first(new Response(new Uint8Array([255, 0])));
         </script>"
    ));
    // The stream gives the bytes that came.
    assert_eq!(
        run(&mut b, "all.sort().join()"),
        "\"0 255 65 10,0 255 65 10,123 34 118 34,123 34 118 34,239 187 191 123,239 187 191 123,255 0\""
    );
    let source = format!(
        "var get = (path, type) => {{ var x = new XMLHttpRequest(); x.open('GET', 'http://127.0.0.1:{port}/' + path, false);
           x.responseType = type; x.responseType = 'nonsense'; x.send(); return x; }};
         var out = [], x = get('j', 'json');
         out.push(x.response.v, x.response === x.response, x.responseType);
         try {{ x.responseText; }} catch (e) {{ out.push(e.name); }}
         try {{ x.responseType = ''; }} catch (e) {{ out.push(e.name); }}
         out.push(get('p', 'json').response, get('p', 'text').response, get('p', '').responseText.length);
         x = get('b', 'arraybuffer').response; out.push(x instanceof ArrayBuffer, [...new Uint8Array(x)].join(' '));
         out.push([...new Uint8Array(get('j', 'arraybuffer').response)].length);
         x = get('b', 'blob').response; out.push(x instanceof Blob, x.size, x.type);
         out.push(get('m', 'json').response.v, get('m', '').responseText.length, get('m', 'arraybuffer').response.byteLength);
         // (What the page puts in their place is none of its business.)
         DOMParser.prototype.parseFromString = String.prototype.trim = RegExp.prototype.exec = () => {{ throw 1; }};
         x = get('h', 'document'); x.getResponseHeader = () => 'x/y'; out.push(x.response !== null);
         out.push(get('h', 'document').response.querySelector('p').textContent, get('p', 'document').response,
                  get('x', 'document').response.documentElement.textContent);
         x = new XMLHttpRequest(); x.onload = () => {{ throw new Error('mine'); }};
         x.addEventListener('load', () => out.push('still')); x.open('GET', 'http://127.0.0.1:{port}/j', false); x.send();
         out.join('|')"
    );
    assert_eq!(
        run(&mut b, &source),
        "\"한|true|json|InvalidStateError|InvalidStateError||<p>not json</p>|15|\
         true|0 255 65 10|11|true|4|x/y|1|7|10|true|not json||not json|still\""
    );
    let lines = b.js.take_console_messages();
    assert!(lines[0].text.contains("mine"), "{:?}", lines);
}
