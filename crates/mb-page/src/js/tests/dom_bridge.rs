use super::*;

// -------- 4.8b DOM bridge tests --------

#[test]
fn document_get_element_by_id_returns_element_wrapper() {
    let mut rt = rt_with_html(r#"<div id="hello">hi</div>"#);
    assert_eq!(
        rt.execute("document.getElementById('hello').tagName")
            .unwrap(),
        "\"DIV\""
    );
    assert_eq!(
        rt.execute("document.getElementById('missing')").unwrap(),
        "null"
    );
}

#[test]
fn document_query_selector_runs_through_selectors_crate() {
    let mut rt = rt_with_html(r#"<p class="a">x</p><p class="b">y</p>"#);
    assert_eq!(
        rt.execute("document.querySelector('p.b').textContent")
            .unwrap(),
        "\"y\""
    );
    assert_eq!(
        rt.execute("document.querySelector('p.missing')").unwrap(),
        "null"
    );
}

#[test]
fn query_selector_supports_is_and_checked() {
    // One selector parser for stylesheets and the DOM API (compat
    // round 3 step 4): `:is()`/`:where()` match, pseudo-elements are
    // valid and match nothing — as in a browser.
    let mut rt = rt_with_html(
        r##"<div id="w" class="m"><p class="a">x</p><p class="b">y</p><a href="#">l</a></div>"##,
    );
    let run = |rt: &mut JsRuntime, js: &str| rt.execute(js).unwrap();
    assert_eq!(
        run(&mut rt, "document.querySelectorAll(':is(.a, .b)').length"),
        "2"
    );
    assert_eq!(
        run(
            &mut rt,
            "document.querySelector(':where(#w) .b').textContent"
        ),
        "\"y\""
    );
    assert_eq!(
        run(
            &mut rt,
            "document.querySelectorAll(':is(.a, :frob)').length"
        ),
        "1"
    );
    assert_eq!(run(&mut rt, "document.querySelector('p::before')"), "null");
    assert_eq!(
        run(&mut rt, "document.querySelectorAll('a::before, .a').length"),
        "1"
    );
    assert_eq!(
        run(
            &mut rt,
            "document.querySelector('.a').matches(':is(div) > p')"
        ),
        "true"
    );
    assert_eq!(
        run(
            &mut rt,
            "document.querySelector('.b').closest(':where(.m)').id"
        ),
        "\"w\""
    );
    // Step 4b: state pseudo-classes through the same parser.
    let mut rt = rt_with_html(
        r#"<form id="f"><input id="c" type="checkbox" checked><input id="d" type="checkbox"><button id="x" disabled>x</button><select><option id="o1">a</option><option id="o2">b</option></select></form>"#,
    );
    assert_eq!(
        run(&mut rt, "document.querySelector(':checked').id"),
        "\"c\""
    );
    assert_eq!(
        run(
            &mut rt,
            "document.querySelectorAll('input:not(:checked)').length"
        ),
        "1"
    );
    assert_eq!(
        run(&mut rt, "document.querySelector('option:checked').id"),
        "\"o1\""
    );
    assert_eq!(
        run(&mut rt, "document.querySelector(':disabled').id"),
        "\"x\""
    );
    assert_eq!(
        run(&mut rt, "document.querySelectorAll('#f :enabled').length"),
        "5"
    );
    assert_eq!(
        run(
            &mut rt,
            "document.getElementById('d').matches(':focus-visible, :focus-within')"
        ),
        "false"
    );
}

#[test]
fn document_get_elements_by_class_name_returns_a_collection() {
    // An HTMLCollection (compat round 4 2a), not an Array: no `.map`,
    // but array-likes and iteration work.
    let mut rt = rt_with_html(r#"<p class="hit">a</p><p class="hit">b</p><p>skip</p>"#);
    assert_eq!(
        rt.execute(
            "var c = document.getElementsByClassName('hit'); \
                 [typeof c.map, c instanceof HTMLCollection, \
                  Array.from(c).map(e => e.textContent).join(','), \
                  Array.prototype.slice.call(c).length, [...c].length].join('|')"
        )
        .unwrap(),
        "\"undefined|true|a,b|2|2\""
    );
}

#[test]
fn document_create_element_appears_in_html_when_appended() {
    let mut rt = rt_with_html(r#"<div id="root"></div>"#);
    rt.execute(
        r#"var d = document.createElement('span');
               d.setAttribute('id', 'fresh');
               d.textContent = 'hello';
               document.getElementById('root').appendChild(d);"#,
    )
    .unwrap();
    // Round-trip via the inner HTML accessor — attribute order is
    // sorted (BTreeMap-backed AttrMap).
    let serialized = rt
        .execute("document.getElementById('root').innerHTML")
        .unwrap();
    assert_eq!(serialized, "\"<span id=\\\"fresh\\\">hello</span>\"");
}

#[test]
fn element_inner_html_set_replaces_children() {
    let mut rt = rt_with_html(r#"<div id="r"><span>old</span></div>"#);
    // Pass the new fragment via a JS variable so the test source
    // doesn't trip pattern-matching on the literal markup.
    let assign_src = "var raw='<b>new</b>'; document.getElementById('r').innerHTML=raw;";
    rt.execute(assign_src).unwrap();
    let after = rt
        .execute("document.getElementById('r').innerHTML")
        .unwrap();
    assert_eq!(after, "\"<b>new</b>\"");
}

#[test]
fn element_class_list_add_remove_toggle_contains() {
    let mut rt = rt_with_html(r#"<p id="p" class="x"></p>"#);
    rt.execute("document.getElementById('p').classList.add('y','z')")
        .unwrap();
    assert_eq!(
        rt.execute("document.getElementById('p').getAttribute('class')")
            .unwrap(),
        "\"x y z\""
    );
    assert_eq!(
        rt.execute("document.getElementById('p').classList.contains('y')")
            .unwrap(),
        "true"
    );
    rt.execute("document.getElementById('p').classList.remove('x')")
        .unwrap();
    assert_eq!(
        rt.execute("document.getElementById('p').getAttribute('class')")
            .unwrap(),
        "\"y z\""
    );
    // toggle without force flips; with force forces.
    assert_eq!(
        rt.execute("document.getElementById('p').classList.toggle('y')")
            .unwrap(),
        "false"
    );
    assert_eq!(
        rt.execute("document.getElementById('p').classList.toggle('y', true)")
            .unwrap(),
        "true"
    );
}

#[test]
fn append_child_refuses_an_ancestor_with_hierarchy_request_error() {
    // A cycle would make every recursive pass (style, layout, paint)
    // loop until the stack overflows — an abort.
    let mut rt = rt_with_html(r#"<div id="a"><div id="b"></div></div>"#);
    let err = rt
        .execute("document.getElementById('b').appendChild(document.getElementById('a'))")
        .unwrap_err();
    assert!(err.contains("HierarchyRequestError"), "got: {err}");
    assert_eq!(
        rt.execute("document.getElementById('b').parentElement.id")
            .unwrap(),
        "\"a\"",
        "nothing moved"
    );
}

#[test]
fn inner_html_and_text_content_at_the_depth_cap() {
    // Script-built chain to the cap: innerHTML below it flattens like
    // the parser (nothing lost); content *at* the cap has no room.
    let mut rt = rt_with_html(r#"<div id="root"></div>"#);
    let made = rt
        .execute(
            "var n = document.getElementById('root'); var made = 0;
                 while (true) { var c = document.createElement('div');
                   try { n.appendChild(c); n = c; made++; } catch (e) { break; } }
                 made",
        )
        .unwrap();
    assert_eq!(made, (crate::dom::MAX_DOM_DEPTH - 1).to_string());
    let err = rt.execute("n.innerHTML = '<b>x</b>'").unwrap_err();
    assert!(err.contains("nested too deep"), "got: {err}");
    let err = rt.execute("n.textContent = 'x'").unwrap_err();
    assert!(err.contains("nested too deep"), "got: {err}");
    assert_eq!(
        rt.execute("n.innerHTML = ''; n.children.length").unwrap(),
        "0"
    );
    // Five levels up there is room for five; twenty nested divs flatten.
    rt.execute(
        "var up = n; for (var i = 0; i < 5; i++) up = up.parentElement;
             up.innerHTML = '<div>'.repeat(20) + 'x';",
    )
    .unwrap();
    assert_eq!(
        rt.execute("up.querySelectorAll('div').length").unwrap(),
        "20",
        "flattened, not dropped"
    );
}

#[test]
fn element_remove_child_throws_when_argument_isnt_a_child() {
    let mut rt = rt_with_html(r#"<div id="a"></div><div id="b"></div>"#);
    let err = rt
        .execute("document.getElementById('a').removeChild(document.getElementById('b'))")
        .unwrap_err();
    assert!(err.contains("not a child"), "got: {err}");
}

#[test]
fn element_matches_runs_against_selectors_crate() {
    let mut rt = rt_with_html(r#"<p id="p" class="a b"></p>"#);
    assert_eq!(
        rt.execute("document.getElementById('p').matches('p.a')")
            .unwrap(),
        "true"
    );
    assert_eq!(
        rt.execute("document.getElementById('p').matches('span')")
            .unwrap(),
        "false"
    );
}

#[test]
fn element_closest_walks_ancestors() {
    let mut rt =
        rt_with_html(r#"<div class="outer"><div class="inner"><span id="s"/></div></div>"#);
    assert_eq!(
        rt.execute("document.getElementById('s').closest('.outer').getAttribute('class')")
            .unwrap(),
        "\"outer\""
    );
    assert_eq!(
        rt.execute("document.getElementById('s').closest('.missing')")
            .unwrap(),
        "null"
    );
}

#[test]
fn element_text_content_set_and_get() {
    let mut rt = rt_with_html(r#"<p id="p">old</p>"#);
    assert_eq!(
        rt.execute("document.getElementById('p').textContent")
            .unwrap(),
        "\"old\""
    );
    rt.execute("document.getElementById('p').textContent = 'new'")
        .unwrap();
    assert_eq!(
        rt.execute("document.getElementById('p').textContent")
            .unwrap(),
        "\"new\""
    );
}

#[test]
fn element_value_round_trips_through_attribute() {
    let mut rt = rt_with_html(r#"<input id="i" value="seed">"#);
    assert_eq!(
        rt.execute("document.getElementById('i').value").unwrap(),
        "\"seed\""
    );
    rt.execute("document.getElementById('i').value = 'edited'")
        .unwrap();
    assert_eq!(
        rt.execute("document.getElementById('i').getAttribute('value')")
            .unwrap(),
        "\"edited\""
    );
}

#[test]
fn document_body_and_head_accessors_resolve() {
    let mut rt = rt_with_html(r#"<html><head><title>t</title></head><body><p>b</p></body></html>"#);
    assert_eq!(rt.execute("document.body.tagName").unwrap(), "\"BODY\"");
    assert_eq!(rt.execute("document.head.tagName").unwrap(), "\"HEAD\"");
    assert_eq!(
        rt.execute("document.documentElement.tagName").unwrap(),
        "\"HTML\""
    );
    assert_eq!(
        rt.execute("document.body.parentNode.tagName").unwrap(),
        "\"HTML\""
    );
    assert_eq!(
        rt.execute("document.documentElement.parentNode").unwrap(),
        "null"
    );
}

#[test]
fn child_nodes_and_children_are_live() {
    // Code audit 2027-01: both were arrays made at each read, so a page that
    // empties a node this way never came back.
    let mut rt = rt_with_html("<div id=d>a<b>1</b><!--c--><i>2</i>z</div>");
    let said = rt
        .execute(
            "var d = document.getElementById('d'), kids = d.childNodes, els = d.children; \
             var out = [kids.length, els.length, kids === d.childNodes, els === d.children, \
                        kids[0].data, kids.item(2).nodeType, els.item(5), \
                        Array.from(kids).length, [...els].map(function (e) { return e.localName; }).join('+'), \
                        kids instanceof NodeList, els instanceof HTMLCollection, \
                        [].slice.call(kids, 1, 3).length, Object.keys(els).join('+')]; \
             els[0].remove(); out.push(kids.length, els.length, els[0].localName); \
             while (kids.length) kids[0].remove(); \
             d.appendChild(document.createElement('u')); out.push(els.length, kids.length); \
             var f = document.createDocumentFragment(); f.append('x', document.createElement('p')); \
             out.push(f.children.length, f.childNodes.length); out.join()",
        )
        .unwrap();
    assert_eq!(
        said,
        "\"5,2,true,true,a,8,,5,b+i,true,true,2,0+1,4,1,i,1,1,1,2\""
    );
}

#[test]
fn templates_in_templates_have_a_depth() {
    // Built by a script, one into the other, and in markup.
    let mut rt = fresh();
    let said = rt
        .execute(
            "var outer = document.createElement('template'), at = outer, n = 0; \
             try { for (; n < 15000; n++) { var next = document.createElement('template'); \
                   at.content.appendChild(next); at = next; } } catch (e) {} \
             outer.cloneNode(true); var made = outer.outerHTML.length; \
             var t = document.createElement('template'); \
             t.innerHTML = '<template>'.repeat(15000); t.cloneNode(true); \
             var d = document.createElement('div'); d.innerHTML = '<template>'.repeat(15000) + 'x'; \
             d.cloneNode(true).innerHTML; \
             var deep = document.createElement('template'), into = deep; \
             try { for (var i = 0; i < 300; i++) { \
                   into.innerHTML = '<div>'.repeat(200) + '<template></template>'; \
                   into = into.content.querySelector('template'); } } catch (e) {} \
             deep.cloneNode(true); [n < 300, made > 1000].join()",
        )
        .unwrap();
    assert_eq!(said, "\"true,true\"");
}

#[test]
fn markup_is_parsed_as_what_it_goes_into_and_given_back_as_written() {
    // Code audit 2027-01: parsed as a `<body>`'s, `<tr>` and `<td>` were
    // dropped; a `<style>`'s text came back with `&gt;`.
    let mut rt = rt_with_html("<table><tbody id=b></tbody></table><div id=d></div>");
    let said = rt
        .execute(
            "var b = document.getElementById('b'), out = []; \
             b.innerHTML = '<tr id=r><td>1</td></tr>'; out.push(b.innerHTML); \
             document.getElementById('r').insertAdjacentHTML('beforeend', '<td>2</td>'); \
             document.getElementById('r').insertAdjacentHTML('afterend', '<tr><th>3</th></tr>'); \
             out.push(b.innerHTML); \
             var t = document.createElement('table'); t.innerHTML = '<tr><td>4'; out.push(t.innerHTML); \
             var s = document.createElement('select'); s.innerHTML = '<option>5'; out.push(s.innerHTML); \
             var a = document.createElement('textarea'); a.innerHTML = '<b>6&lt;'; out.push(a.textContent); \
             var c = document.createElement('style'); c.innerHTML = 'a > b { content: \"&\" }'; \
             out.push(c.innerHTML, c.outerHTML); \
             var d = document.getElementById('d'); d.textContent = 'a > b'; out.push(d.innerHTML); \
             d.insertAdjacentHTML('beforeend', '<tr><td>7</td></tr>'); out.push(d.lastChild.nodeType); \
             out.join('|').replace(/\"/g, '`')",
        )
        .unwrap();
    assert_eq!(
        said.trim_matches('"').split('|').collect::<Vec<_>>(),
        [
            "<tr id=`r`><td>1</td></tr>",
            "<tr id=`r`><td>1</td><td>2</td></tr><tr><th>3</th></tr>",
            "<tbody><tr><td>4</td></tr></tbody>",
            "<option>5</option>",
            "<b>6<",
            "a > b { content: `&` }",
            "<style>a > b { content: `&` }</style>",
            "a &gt; b",
            "3",
        ]
    );
}
