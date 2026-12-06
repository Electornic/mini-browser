// MutationObserver (compat round 6 2a — docs/compat-round6.md "2단계").

use super::*;

/// Run `setup` (which observes and mutates), then return `log` as the page
/// left it once the microtasks drained.
fn log_after(rt: &mut JsRuntime, setup: &str) -> String {
    rt.execute(&format!("var log = []; {setup}")).unwrap();
    rt.execute("log.join(' ')").unwrap()
}

#[test]
fn attribute_filter_and_old_value() {
    let mut rt = rt_with_html("<div><p id=t class=a></p></div>");
    let log = log_after(
        &mut rt,
        "var t = document.getElementById('t');\
         new MutationObserver(function (rs) { rs.forEach(function (r) {\
           log.push(r.type + ':' + r.attributeName + ':' + r.oldValue + ':' + (r.target === t)); }); })\
           .observe(t, { attributeFilter: ['class', 'data-x'], attributeOldValue: true });\
         t.setAttribute('title', 'skip'); t.classList.add('b'); t.dataset.x = '1';\
         t.removeAttribute('data-x'); t.removeAttribute('missing');",
    );
    assert_eq!(
        log,
        "\"attributes:class:a:true attributes:data-x:null:true attributes:data-x:1:true\""
    );
}

#[test]
fn old_values_only_when_asked_and_character_data() {
    let mut rt = rt_with_html("<div id=d>x</div>");
    let log = log_after(
        &mut rt,
        "var d = document.getElementById('d'); var text = d.firstChild;\
         new MutationObserver(function (rs) { rs.forEach(function (r) { log.push(r.type + ':' + r.oldValue); }); })\
           .observe(d, { attributes: true, characterData: true, characterDataOldValue: true, subtree: true });\
         d.id = 'e'; text.data = 'y'; d.style.color = 'red';",
    );
    assert_eq!(log, "\"attributes:null characterData:x attributes:null\"");
}

#[test]
fn subtree_off_ignores_descendants_and_disconnect_stops_records() {
    let mut rt = rt_with_html("<div id=root><p id=kid></p></div>");
    let log = log_after(
        &mut rt,
        "var root = document.getElementById('root'), kid = document.getElementById('kid');\
         var o = new MutationObserver(function (rs) { rs.forEach(function (r) { log.push(r.type); }); });\
         o.observe(root, { childList: true, attributes: true });\
         kid.setAttribute('a', '1'); kid.appendChild(document.createElement('i'));\
         root.setAttribute('b', '2');",
    );
    assert_eq!(log, "\"attributes\"");
    let log = log_after(
        &mut rt,
        "o.disconnect(); root.setAttribute('c', '3'); root.appendChild(document.createElement('b'));",
    );
    assert_eq!(log, "\"\"");
}

#[test]
fn take_records_empties_the_queue_before_delivery() {
    let mut rt = rt_with_html("<div id=root></div>");
    rt.execute(
        "var root = document.getElementById('root'); var calls = 0;\
         var o = new MutationObserver(function () { calls++; });\
         o.observe(root, { childList: true });\
         root.appendChild(document.createElement('p'));\
         var taken = o.takeRecords();\
         var shape = taken.length + ':' + taken[0].type + ':' + taken[0].addedNodes.length +\
           ':' + (taken[0].addedNodes[0] === root.firstChild) + ':' + (taken[0] instanceof MutationRecord);",
    )
    .unwrap();
    assert_eq!(rt.execute("shape").unwrap(), "\"1:childList:1:true:true\"");
    assert_eq!(rt.execute("calls").unwrap(), "0");
}

#[test]
fn moves_and_fragments_record_both_sides_with_siblings() {
    let mut rt = rt_with_html(
        "<div><ul id=a><li id=x></li><li id=y></li></ul><ul id=b><li id=z></li></ul></div>",
    );
    let log = log_after(
        &mut rt,
        "var a = document.getElementById('a'), b = document.getElementById('b');\
         var x = document.getElementById('x'), z = document.getElementById('z');\
         function name(n) { return n ? n.id || n.nodeName : '-'; }\
         new MutationObserver(function (rs) { rs.forEach(function (r) {\
           log.push(name(r.target) + '+' + r.addedNodes.length + '-' + r.removedNodes.length +\
             '<' + name(r.previousSibling) + '>' + name(r.nextSibling)); }); })\
           .observe(document, { childList: true, subtree: true });\
         b.insertBefore(x, z);\
         var f = document.createDocumentFragment();\
         f.appendChild(document.createElement('em')); f.appendChild(document.createElement('em'));\
         a.appendChild(f);\
         b.replaceChild(document.createElement('hr'), z);",
    );
    // The fragment isn't under the document: only its insertion shows.
    assert_eq!(log, "\"a+0-1<->y b+1-0<->z a+2-0<y>- b+1-1<x>-\"");
}

#[test]
fn inner_html_and_text_content_are_one_record_each() {
    let mut rt = rt_with_html("<div id=d><p></p><p></p></div>");
    let log = log_after(
        &mut rt,
        "var d = document.getElementById('d');\
         new MutationObserver(function (rs) { rs.forEach(function (r) {\
           log.push(r.addedNodes.length + '/' + r.removedNodes.length); }); })\
           .observe(d, { childList: true });\
         d.innerHTML = '<i></i><b></b><u></u>'; d.textContent = 'plain';",
    );
    assert_eq!(log, "\"3/2 1/3\"");
}

#[test]
fn records_batch_into_one_microtask_after_the_script() {
    let mut rt = rt_with_html("<div id=d></div>");
    rt.execute(
        "var d = document.getElementById('d'); var seen = [];\
         new MutationObserver(function (rs) { seen.push(rs.length); }).observe(d, { attributes: true });\
         d.setAttribute('a', '1'); d.setAttribute('b', '2');\
         Promise.resolve().then(function () { seen.push('p'); });\
         seen.push('sync');",
    )
    .unwrap();
    assert_eq!(rt.execute("seen.join()").unwrap(), "\"sync,2,p\"");
}

#[test]
fn observe_validates_its_options() {
    let mut rt = fresh();
    for (options, ok) in [
        ("{}", false),
        ("{ attributeOldValue: true }", true),
        ("{ attributes: false, attributeFilter: [] }", false),
        ("{ characterDataOldValue: true }", true),
        ("{ childList: true }", true),
    ] {
        let result = rt
            .execute(&format!(
                "(function () {{ try {{ new MutationObserver(function () {{}})\
                   .observe(document.createElement('p'), {options}); return 'ok'; }}\
                   catch (e) {{ return e.constructor.name; }} }})()"
            ))
            .unwrap();
        let expected = if ok { "\"ok\"" } else { "\"TypeError\"" };
        assert_eq!(result, expected, "{options}");
    }
    assert_eq!(
        rt.execute("(function () { try { new MutationObserver(1); } catch (e) { return e.constructor.name; } })()")
            .unwrap(),
        "\"TypeError\""
    );
}

#[test]
fn a_self_feeding_observer_stops_at_the_delivery_cap() {
    let mut rt = rt_with_html("<div id=d></div>");
    rt.execute(
        "var d = document.getElementById('d'); var k = 0;\
         new MutationObserver(function () { d.setAttribute('n', String(++k)); })\
           .observe(d, { attributes: true });\
         d.setAttribute('n', '0');",
    )
    .unwrap();
    assert_eq!(rt.execute("k").unwrap(), "100");
    let lines: Vec<String> = rt
        .take_console_messages()
        .into_iter()
        .map(|m| m.text)
        .filter(|t| t.contains("MutationObserver"))
        .collect();
    assert_eq!(lines.len(), 1, "{lines:?}");
    // The next checkpoint delivers again.
    rt.execute("d.setAttribute('n', 'again');").unwrap();
    assert_eq!(rt.execute("k > 100").unwrap(), "true");
}

#[test]
fn a_microtask_loop_stops_at_the_job_cap() {
    let mut rt = fresh();
    rt.execute("var n = 0; (function spin() { n++; queueMicrotask(spin); })();")
        .unwrap();
    assert!(rt.has_microtasks_left());
    let n: u64 = rt.execute("n").unwrap().parse().unwrap();
    assert!((100_000..=100_001).contains(&n), "{n}");
    let lines: Vec<String> = rt
        .take_console_messages()
        .into_iter()
        .map(|m| m.text)
        .filter(|t| t.contains("microtasks in one checkpoint"))
        .collect();
    assert!(!lines.is_empty(), "{lines:?}");
}
