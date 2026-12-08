use super::*;

// -------- Tier 1 #5: prototype inheritance (keystone) --------

#[test]
fn element_wrapper_inherits_html_element_prototype_chain() {
    let mut rt = rt_with_html(r#"<div id="d"></div>"#);
    assert_eq!(
        rt.execute("document.getElementById('d') instanceof HTMLElement")
            .unwrap(),
        "true"
    );
    assert_eq!(
        rt.execute("document.getElementById('d') instanceof Element")
            .unwrap(),
        "true"
    );
    assert_eq!(
        rt.execute("document.getElementById('d') instanceof Node")
            .unwrap(),
        "true"
    );
    assert_eq!(
        rt.execute("Object.getPrototypeOf(document.getElementById('d')) === HTMLElement.prototype")
            .unwrap(),
        "true"
    );
}

#[test]
fn element_members_live_on_prototype_with_only_node_id_own() {
    let mut rt = rt_with_html(r#"<div id="d"></div>"#);
    // Accessors/methods moved off the instance onto the shared proto.
    assert_eq!(
        rt.execute("document.getElementById('d').hasOwnProperty('tagName')")
            .unwrap(),
        "false"
    );
    assert_eq!(
        rt.execute("document.getElementById('d').hasOwnProperty('getAttribute')")
            .unwrap(),
        "false"
    );
    // `_nodeId` is the lone (non-enumerable) own slot each wrapper carries.
    assert_eq!(
        rt.execute("Object.getOwnPropertyNames(document.getElementById('d')).join(',')")
            .unwrap(),
        "\"_nodeId\""
    );
    // ...and the inherited accessor still resolves through the chain.
    assert_eq!(
        rt.execute("document.getElementById('d').tagName").unwrap(),
        "\"DIV\""
    );
}

#[test]
fn polyfill_patch_on_element_prototype_is_visible_to_wrapper() {
    let mut rt = rt_with_html(r#"<section id="s"></section>"#);
    // A polyfill adds a method to Element.prototype (one we don't
    // define ourselves). The wrapper must pick it up via the chain,
    // with `this` bound to the wrapper. This is the whole point of the
    // keystone: the OLD per-instance model could never see this patch.
    rt.execute("Element.prototype.describe = function () { return 'I am ' + this.tagName; };")
        .unwrap();
    assert_eq!(
        rt.execute("document.getElementById('s').describe()")
            .unwrap(),
        "\"I am SECTION\""
    );
}

#[test]
fn text_wrapper_inherits_text_prototype_chain() {
    let mut rt = rt_with_html("");
    rt.execute("var t = document.createTextNode('hi')").unwrap();
    assert_eq!(rt.execute("t instanceof Text").unwrap(), "true");
    assert_eq!(rt.execute("t instanceof CharacterData").unwrap(), "true");
    assert_eq!(rt.execute("t instanceof Node").unwrap(), "true");
    assert_eq!(rt.execute("t.nodeType").unwrap(), "3");
    assert_eq!(rt.execute("t.textContent").unwrap(), "\"hi\"");
}

#[test]
fn fragment_wrapper_inherits_document_fragment_prototype() {
    let mut rt = rt_with_html("");
    rt.execute("var f = document.createDocumentFragment()")
        .unwrap();
    assert_eq!(rt.execute("f instanceof DocumentFragment").unwrap(), "true");
    assert_eq!(rt.execute("f instanceof Node").unwrap(), "true");
    assert_eq!(rt.execute("f.nodeType").unwrap(), "11");
}

// -------- Tier 1 #6: getBoundingClientRect / offset* / client* --------

#[test]
fn get_bounding_client_rect_reads_pushed_layout_rects() {
    let mut rt = rt_with_html(r#"<div id="d"></div>"#);
    let nid = id_to_node(&rt, "d");
    let mut rects = HashMap::new();
    rects.insert(
        nid,
        ElementRect {
            painted: None,
            x: 10.0,
            y: 20.0,
            width: 100.0,
            height: 40.0,
            client_width: 96.0,
            client_height: 36.0,
            content_left: 2.0,
            content_top: 2.0,
            content_width: 92.0,
            content_height: 32.0,
            container: None,
            pin_link: None,
            fragments: Vec::new(),
            border_left: 2.0,
            border_top: 2.0,
            position: Default::default(),
        },
    );
    rt.set_layout_rects(rects);
    // DOMRect-shaped object: x/y/width/height plus derived edges.
    assert_eq!(
        rt.execute(
            "var r = document.getElementById('d').getBoundingClientRect();\
                 [r.x, r.y, r.width, r.height, r.left, r.top, r.right, r.bottom].join(',')"
        )
        .unwrap(),
        "\"10,20,100,40,10,20,110,60\""
    );
    // Border-box offset*, padding-box client*, integer-rounded.
    assert_eq!(
        rt.execute("document.getElementById('d').offsetWidth")
            .unwrap(),
        "100"
    );
    assert_eq!(
        rt.execute("document.getElementById('d').offsetHeight")
            .unwrap(),
        "40"
    );
    assert_eq!(
        rt.execute("document.getElementById('d').clientWidth")
            .unwrap(),
        "96"
    );
    assert_eq!(
        rt.execute("document.getElementById('d').clientHeight")
            .unwrap(),
        "36"
    );
}

#[test]
fn get_bounding_client_rect_is_zero_without_layout() {
    // No `set_layout_rects` call → the element has no box yet, so reads
    // collapse to zero (matches a browser pre-layout / display:none).
    let mut rt = rt_with_html(r#"<div id="d"></div>"#);
    assert_eq!(
        rt.execute(
            "var r = document.getElementById('d').getBoundingClientRect();\
                 [r.width, r.height, r.top, r.left].join(',')"
        )
        .unwrap(),
        "\"0,0,0,0\""
    );
    assert_eq!(
        rt.execute("document.getElementById('d').offsetWidth")
            .unwrap(),
        "0"
    );
    assert_eq!(
        rt.execute("document.getElementById('d').clientHeight")
            .unwrap(),
        "0"
    );
}

// -------- Tier 1 #7: node-level DOM + reflected props + on* --------

#[test]
fn node_level_traversal_includes_text_nodes() {
    let mut rt = rt_with_html(r#"<p id="p">a<b>x</b>c</p>"#);
    // childNodes sees all three (text, <b>, text); children only the <b>.
    assert_eq!(
        rt.execute("document.getElementById('p').childNodes.length")
            .unwrap(),
        "3"
    );
    assert_eq!(
        rt.execute("document.getElementById('p').children.length")
            .unwrap(),
        "1"
    );
    assert_eq!(
        rt.execute("document.getElementById('p').firstChild.nodeType")
            .unwrap(),
        "3"
    );
    assert_eq!(
        rt.execute("document.getElementById('p').firstChild.data")
            .unwrap(),
        "\"a\""
    );
    assert_eq!(
        rt.execute("document.getElementById('p').lastChild.data")
            .unwrap(),
        "\"c\""
    );
    // text "a" -> <b> -> text "c" via nextSibling.
    assert_eq!(
        rt.execute("document.getElementById('p').firstChild.nextSibling.tagName")
            .unwrap(),
        "\"B\""
    );
    assert_eq!(
        rt.execute("document.getElementById('p').firstChild.nextSibling.nextSibling.data")
            .unwrap(),
        "\"c\""
    );
    assert_eq!(
        rt.execute("document.getElementById('p').lastChild.previousSibling.tagName")
            .unwrap(),
        "\"B\""
    );
}

#[test]
fn parent_node_resolves_for_text_and_element() {
    let mut rt = rt_with_html(r#"<div id="d"><span id="s">hi</span></div>"#);
    assert_eq!(
        rt.execute("document.getElementById('s').parentNode.id")
            .unwrap(),
        "\"d\""
    );
    // The text node "hi" climbs back to its <span> parent.
    assert_eq!(
        rt.execute("document.getElementById('s').firstChild.parentNode.id")
            .unwrap(),
        "\"s\""
    );
}

#[test]
fn text_node_data_and_node_value_round_trip() {
    let mut rt = rt_with_html(r#"<p id="p">old</p>"#);
    assert_eq!(
        rt.execute("document.getElementById('p').firstChild.data")
            .unwrap(),
        "\"old\""
    );
    assert_eq!(
        rt.execute("document.getElementById('p').firstChild.nodeValue")
            .unwrap(),
        "\"old\""
    );
    assert_eq!(
        rt.execute("document.getElementById('p').firstChild.nodeName")
            .unwrap(),
        "\"#text\""
    );
    rt.execute("document.getElementById('p').firstChild.data = 'mid'")
        .unwrap();
    assert_eq!(
        rt.execute("document.getElementById('p').textContent")
            .unwrap(),
        "\"mid\""
    );
    rt.execute("document.getElementById('p').firstChild.nodeValue = 'new'")
        .unwrap();
    assert_eq!(
        rt.execute("document.getElementById('p').textContent")
            .unwrap(),
        "\"new\""
    );
}

#[test]
fn a_node_has_one_wrapper_so_identity_and_expandos_hold() {
    // Preact keeps its listener table on the DOM node (`dom.l`) and
    // reads it back through `this` in the event proxy; frameworks also
    // compare nodes with ===. Both need one wrapper per node.
    let mut rt = rt_with_html(r#"<div id="d"><p id="p">t</p></div>"#);
    assert_eq!(
        rt.execute(
            "var d = document.getElementById('d'); \
                 d === document.querySelector('#d') && \
                 d.firstChild === document.getElementById('p') && \
                 d.firstChild.firstChild === d.firstChild.firstChild && \
                 d.firstChild.parentNode === d"
        )
        .unwrap(),
        "true"
    );
    rt.execute("document.getElementById('d').l = { n: 7 }")
        .unwrap();
    assert_eq!(rt.execute("document.querySelector('#d').l.n").unwrap(), "7");
    let created = rt
        .execute("var c = document.createElement('span'); d.appendChild(c); c === d.lastChild")
        .unwrap();
    assert_eq!(created, "true");
}

#[test]
fn idl_properties_reflect_their_content_attributes() {
    let mut rt = rt_with_html(
        r#"<div><input id="i"><button id="b">x</button><label id="l">L</label></div>"#,
    );
    let eval = |rt: &mut JsRuntime, js: &str| rt.execute(js).unwrap();
    assert_eq!(
        eval(&mut rt, "document.getElementById('b').localName"),
        "\"button\""
    );
    // Enumerated `type`: default state when absent, lowercased on read.
    assert_eq!(
        eval(&mut rt, "document.getElementById('i').type"),
        "\"text\""
    );
    assert_eq!(
        eval(&mut rt, "document.getElementById('b').type"),
        "\"submit\""
    );
    eval(&mut rt, "document.getElementById('i').type = 'CheckBox'");
    assert_eq!(
        eval(&mut rt, "document.getElementById('i').getAttribute('type')"),
        "\"CheckBox\""
    );
    assert_eq!(
        eval(&mut rt, "document.getElementById('i').type"),
        "\"checkbox\""
    );
    // Booleans: presence of the attribute; false removes it.
    eval(&mut rt, "document.getElementById('i').checked = true");
    assert_eq!(
        eval(
            &mut rt,
            "document.getElementById('i').getAttribute('checked')"
        ),
        "\"\""
    );
    eval(&mut rt, "document.getElementById('i').checked = 0");
    assert_eq!(
        eval(
            &mut rt,
            "document.getElementById('i').hasAttribute('checked')"
        ),
        "false"
    );
    eval(&mut rt, "document.getElementById('i').readOnly = 'yes'");
    assert_eq!(
        eval(
            &mut rt,
            "document.getElementById('i').getAttribute('readonly')"
        ),
        "\"\""
    );
    assert_eq!(
        eval(&mut rt, "document.getElementById('b').disabled"),
        "false"
    );
    assert_eq!(
        eval(
            &mut rt,
            "document.getElementById('b').toggleAttribute('disabled')"
        ),
        "true"
    );
    assert_eq!(
        eval(&mut rt, "document.getElementById('b').disabled"),
        "true"
    );
    assert_eq!(
        eval(
            &mut rt,
            "document.getElementById('b').toggleAttribute('disabled', true)"
        ),
        "true"
    );
    assert_eq!(
        eval(&mut rt, "document.getElementById('b').disabled"),
        "true"
    );
    // Renamed reflections and plain strings.
    eval(&mut rt, "document.getElementById('l').htmlFor = 'i'");
    assert_eq!(
        eval(&mut rt, "document.getElementById('l').getAttribute('for')"),
        "\"i\""
    );
    assert_eq!(
        eval(&mut rt, "document.getElementById('i').placeholder"),
        "\"\""
    );
    eval(
        &mut rt,
        "document.getElementById('i').placeholder = 'Search'",
    );
    assert_eq!(
        eval(
            &mut rt,
            "document.getElementById('i').getAttribute('placeholder')"
        ),
        "\"Search\""
    );
}

#[test]
fn class_name_property_reflects_class_attribute() {
    let mut rt = rt_with_html(r#"<div id="d" class="a b"></div>"#);
    assert_eq!(
        rt.execute("document.getElementById('d').className")
            .unwrap(),
        "\"a b\""
    );
    rt.execute("document.getElementById('d').className = 'x y z'")
        .unwrap();
    assert_eq!(
        rt.execute("document.getElementById('d').getAttribute('class')")
            .unwrap(),
        "\"x y z\""
    );
    assert_eq!(
        rt.execute("document.getElementById('d').classList.contains('y')")
            .unwrap(),
        "true"
    );
    // nodeName uppercase; nodeValue null for elements.
    assert_eq!(
        rt.execute("document.getElementById('d').nodeName").unwrap(),
        "\"DIV\""
    );
    assert_eq!(
        rt.execute("document.getElementById('d').nodeValue")
            .unwrap(),
        "null"
    );
}

#[test]
fn id_property_reflects_id_attribute() {
    let mut rt = rt_with_html(r#"<div id="orig"></div>"#);
    rt.execute("var d = document.getElementById('orig'); d.id = 'renamed';")
        .unwrap();
    assert_eq!(rt.execute("d.id").unwrap(), "\"renamed\"");
    assert_eq!(
        rt.execute("document.getElementById('renamed') !== null")
            .unwrap(),
        "true"
    );
}

#[test]
fn remove_attribute_drops_the_attribute() {
    let mut rt = rt_with_html(r#"<input id="i" name="q">"#);
    assert_eq!(
        rt.execute("document.getElementById('i').getAttribute('name')")
            .unwrap(),
        "\"q\""
    );
    rt.execute("document.getElementById('i').removeAttribute('name')")
        .unwrap();
    assert_eq!(
        rt.execute("document.getElementById('i').getAttribute('name')")
            .unwrap(),
        "null"
    );
}

#[test]
fn on_event_handler_property_registers_replaces_and_clears() {
    let mut rt = rt_with_html(r#"<button id="b">x</button>"#);
    rt.execute(
        "var log = []; var b = document.getElementById('b');\
             b.onclick = function () { log.push('first'); };",
    )
    .unwrap();
    let nid = id_to_node(&rt, "b");
    rt.dispatch_event(nid, "click");
    assert_eq!(rt.execute("log.join(',')").unwrap(), "\"first\"");
    // Reassigning replaces rather than stacking a second listener.
    rt.execute("b.onclick = function () { log.push('second'); };")
        .unwrap();
    rt.dispatch_event(nid, "click");
    assert_eq!(rt.execute("log.join(',')").unwrap(), "\"first,second\"");
    assert_eq!(rt.execute("typeof b.onclick").unwrap(), "\"function\"");
    // Null clears it.
    rt.execute("b.onclick = null;").unwrap();
    rt.dispatch_event(nid, "click");
    assert_eq!(rt.execute("log.join(',')").unwrap(), "\"first,second\"");
    assert_eq!(rt.execute("b.onclick").unwrap(), "null");
}

#[test]
fn create_element_ns_creates_a_plain_element() {
    let mut rt = rt_with_html(r#"<div id="r"></div>"#);
    rt.execute(
        "var svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');\
             document.getElementById('r').appendChild(svg);",
    )
    .unwrap();
    assert_eq!(
        rt.execute("document.getElementById('r').children.length")
            .unwrap(),
        "1"
    );
    assert_eq!(
        rt.execute("document.getElementById('r').firstChild.tagName")
            .unwrap(),
        "\"SVG\""
    );
}

#[test]
fn resize_observer_reports_content_boxes_from_pushed_layout_rects() {
    // Compat round 6 2b: `__mb_ro_update` (the host calls it after
    // layout) reports each observed element whose box changed; an element
    // without a box is 0×0; unobserve / disconnect stop reports.
    let mut rt = rt_with_html(r#"<div><div id="a"></div><span id="s"></span></div>"#);
    let a = id_to_node(&rt, "a");
    let rect = |w: f32| ElementRect {
        painted: None,
        x: 0.0,
        y: 0.0,
        width: w + 4.0,
        height: 24.0,
        client_width: w + 4.0,
        client_height: 24.0,
        content_left: 2.0,
        content_top: 2.0,
        content_width: w,
        content_height: 20.0,
        container: None,
        pin_link: None,
        fragments: Vec::new(),
        border_left: 0.0,
        border_top: 0.0,
        position: Default::default(),
    };
    rt.set_layout_rects(HashMap::from([(a, rect(100.0))]));
    rt.execute(
        "var log = []; var ro = new ResizeObserver(function (es) { es.forEach(function (e) {\
           log.push(e.target.id + ':' + e.contentRect.width + 'x' + e.contentRect.height); }); });\
         ro.observe(document.getElementById('a')); ro.observe(document.getElementById('s'));",
    )
    .unwrap();
    assert!(rt.has_pending_resize_observations());
    rt.update_resize_observers();
    assert_eq!(rt.execute("log.join(' ')").unwrap(), "\"a:100x20 s:0x0\"");
    // A delivery asks for one more frame; a quiet pass clears it.
    assert!(rt.has_pending_resize_observations());
    rt.update_resize_observers();
    assert!(!rt.has_pending_resize_observations());
    rt.set_layout_rects(HashMap::from([(a, rect(150.0))]));
    rt.update_resize_observers();
    assert_eq!(
        rt.execute("log.join(' ')").unwrap(),
        "\"a:100x20 s:0x0 a:150x20\""
    );
    rt.execute("ro.disconnect();").unwrap();
    rt.set_layout_rects(HashMap::from([(a, rect(10.0))]));
    rt.update_resize_observers();
    assert_eq!(rt.execute("log.length").unwrap(), "3");
}
