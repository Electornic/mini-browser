use super::*;

// -------- Tier 0 SPA: querySelectorAll + element.style --------

#[test]
fn document_query_selector_all_returns_all_matches_in_order() {
    let mut rt = rt_with_html(r#"<p class="a">1</p><p class="a">2</p><span class="a">3</span>"#);
    assert_eq!(
        rt.execute("document.querySelectorAll('p.a').length")
            .unwrap(),
        "2"
    );
    assert_eq!(
        rt.execute("document.querySelectorAll('.a').map(e => e.textContent).join(',')")
            .unwrap(),
        "\"1,2,3\""
    );
    assert_eq!(
        rt.execute("document.querySelectorAll('.none').length")
            .unwrap(),
        "0"
    );
}

#[test]
fn element_query_selector_all_scopes_to_descendants() {
    let mut rt = rt_with_html(
        r#"<div id="root"><p class="x">a</p><section><p class="x">b</p></section></div><p class="x">outside</p>"#,
    );
    assert_eq!(
        rt.execute("document.getElementById('root').querySelectorAll('.x').length")
            .unwrap(),
        "2"
    );
    assert_eq!(
        rt.execute("document.getElementById('root').querySelector('.x').textContent")
            .unwrap(),
        "\"a\""
    );
    assert_eq!(
        rt.execute("document.getElementById('root').querySelector('.missing')")
            .unwrap(),
        "null"
    );
}

#[test]
fn element_style_property_round_trips_through_attribute() {
    let mut rt = rt_with_html(r#"<div id="d"></div>"#);
    rt.execute("document.getElementById('d').style.display = 'none'")
        .unwrap();
    assert_eq!(
        rt.execute("document.getElementById('d').getAttribute('style')")
            .unwrap(),
        "\"display: none\""
    );
    assert_eq!(
        rt.execute("document.getElementById('d').style.display")
            .unwrap(),
        "\"none\""
    );
}

#[test]
fn element_style_camel_case_maps_to_kebab() {
    let mut rt = rt_with_html(r#"<div id="d" style="color: red"></div>"#);
    rt.execute("document.getElementById('d').style.backgroundColor = 'blue'")
        .unwrap();
    assert_eq!(
        rt.execute("document.getElementById('d').getAttribute('style')")
            .unwrap(),
        "\"color: red; background-color: blue\""
    );
    assert_eq!(
        rt.execute("document.getElementById('d').style.backgroundColor")
            .unwrap(),
        "\"blue\""
    );
    assert_eq!(
        rt.execute("document.getElementById('d').style.color")
            .unwrap(),
        "\"red\""
    );
}

#[test]
fn element_style_css_text_set_get_and_remove_property() {
    let mut rt = rt_with_html(r#"<div id="d"></div>"#);
    rt.execute("document.getElementById('d').style.cssText = 'margin: 0; padding: 4px'")
        .unwrap();
    assert_eq!(
        rt.execute("document.getElementById('d').style.getPropertyValue('padding')")
            .unwrap(),
        "\"4px\""
    );
    rt.execute("document.getElementById('d').style.removeProperty('margin')")
        .unwrap();
    assert_eq!(
        rt.execute("document.getElementById('d').getAttribute('style')")
            .unwrap(),
        "\"padding: 4px\""
    );
    // Assigning '' deletes the declaration.
    rt.execute("document.getElementById('d').style.padding = ''")
        .unwrap();
    assert_eq!(
        rt.execute("document.getElementById('d').style.cssText")
            .unwrap(),
        "\"\""
    );
}

#[test]
fn create_document_fragment_flushes_children_on_append() {
    let mut rt = rt_with_html(r#"<div id="root"></div>"#);
    rt.execute(
        r#"var frag = document.createDocumentFragment();
               var a = document.createElement('span'); a.textContent = 'a';
               var b = document.createElement('span'); b.textContent = 'b';
               frag.appendChild(a); frag.appendChild(b);
               document.getElementById('root').appendChild(frag);"#,
    )
    .unwrap();
    // Both spans land in the parent; the fragment itself leaves no node.
    assert_eq!(
        rt.execute("document.getElementById('root').children.length")
            .unwrap(),
        "2"
    );
    assert_eq!(
        rt.execute("document.getElementById('root').innerHTML")
            .unwrap(),
        "\"<span>a</span><span>b</span>\""
    );
    // Fragment is emptied after the flush.
    assert_eq!(rt.execute("frag.childNodes.length").unwrap(), "0");
    assert_eq!(rt.execute("frag.nodeType").unwrap(), "11");
}

// -------- Tier 0 SPA: history + window/doc events + readyState --------

#[test]
fn history_push_state_updates_stack_and_location_without_refetch() {
    let mut rt = fresh();
    rt.set_location_url("https://example.com/home");
    rt.execute("history.pushState({page: 1}, '', '/users/1')")
        .unwrap();
    assert_eq!(rt.execute("history.length").unwrap(), "2");
    assert_eq!(rt.execute("location.pathname").unwrap(), "\"/users/1\"");
    assert_eq!(
        rt.execute("location.href").unwrap(),
        "\"https://example.com/users/1\""
    );
    assert_eq!(rt.execute("history.state.page").unwrap(), "1");
    // replaceState swaps the current entry rather than growing the stack.
    rt.execute("history.replaceState({page: 2}, '', '/users/2')")
        .unwrap();
    assert_eq!(rt.execute("history.length").unwrap(), "2");
    assert_eq!(rt.execute("location.pathname").unwrap(), "\"/users/2\"");
    assert_eq!(rt.execute("history.state.page").unwrap(), "2");
}

#[test]
fn an_address_given_to_push_state_is_resolved_as_any_other() {
    let mut rt = fresh();
    rt.set_location_url("https://example.com/a/b?q#h");
    let said = rt
        .execute(
            "var out = []; ['../c/./d', '/login?next=https://b.test/x', '?u=http://b.test/', '#://', \
             '', '/한글 1', '//example.com:443/e', ' /f ', 'https://EXAMPLE.com'].forEach(function (to) { \
             history.replaceState(null, '', to); out.push(location.href.slice(19)); }); out.join(' ')",
        )
        .unwrap();
    assert_eq!(
        said,
        "\"/c/d /login?next=https://b.test/x /login?u=http://b.test/ /login?u=http://b.test/#:// \
         /login?u=http://b.test/ /%ED%95%9C%EA%B8%80%201 /e /f /\""
    );
    for to in [
        "https://example.com:444/",
        "http://example.com/",
        "https://bank.test@example.com/",
        "//b.test/",
        "\\\\\\\\b.test",
        "https://",
        "javascript:1",
    ] {
        let said = rt
            .execute(&format!(
                "try {{ history.pushState(null, '', '{to}'); location.href }} catch (e) {{ e.name }}"
            ))
            .unwrap();
        assert_eq!(said, "\"SecurityError\"", "{to}");
    }
}

#[test]
fn push_state_refuses_another_origin() {
    // The browser mirrors location into the agent's trusted `url:` line,
    // so a page must not be able to claim another site's address.
    let mut rt = rt_with_html("<div></div>");
    rt.set_location_url("https://example.com/home");
    assert_eq!(
        rt.execute(
            "try { history.pushState({}, '', 'https://bank.example/'); 'no throw' } \
                 catch (e) { e.name }"
        )
        .unwrap(),
        "\"SecurityError\""
    );
    assert_eq!(
        rt.execute(
            "try { history.replaceState(null, '', '//bank.example/x'); 1 } catch (e) { e.name }"
        )
        .unwrap(),
        "\"SecurityError\""
    );
    assert_eq!(rt.location_href(), "https://example.com/home");
    assert_eq!(rt.execute("history.length").unwrap(), "1");
    // Same origin, absolute or relative, still works.
    rt.execute(
        "history.pushState({}, '', 'https://EXAMPLE.com/a'); history.pushState({}, '', 'b')",
    )
    .unwrap();
    assert_eq!(rt.location_href(), "https://example.com/b");
    assert!(rt.can_traverse_history(-2));
    assert!(!rt.can_traverse_history(1));
}

#[test]
fn history_back_and_forward_fire_popstate_and_restore_location() {
    let mut rt = fresh();
    rt.set_location_url("https://example.com/a");
    rt.execute(
        r#"var seenState = null; var seenPath = null;
               window.addEventListener('popstate', function (e) {
                   seenState = e.state ? e.state.n : null;
                   seenPath = location.pathname;
               });
               history.pushState({n: 1}, '', '/b');
               history.pushState({n: 2}, '', '/c');
               history.back();"#,
    )
    .unwrap();
    assert_eq!(rt.execute("location.pathname").unwrap(), "\"/b\"");
    assert_eq!(rt.execute("seenState").unwrap(), "1");
    assert_eq!(rt.execute("seenPath").unwrap(), "\"/b\"");
    rt.execute("history.forward()").unwrap();
    assert_eq!(rt.execute("location.pathname").unwrap(), "\"/c\"");
    assert_eq!(rt.execute("seenState").unwrap(), "2");
}

#[test]
fn dispatch_global_event_fires_window_and_document_listeners() {
    let mut rt = rt_with_html("");
    rt.execute(
        r#"var hits = [];
               window.addEventListener('load', function () { hits.push('load'); });
               document.addEventListener('DOMContentLoaded', function () { hits.push('dcl'); });"#,
    )
    .unwrap();
    rt.dispatch_global_event("document", "DOMContentLoaded");
    rt.dispatch_global_event("window", "load");
    assert_eq!(rt.execute("hits.join(',')").unwrap(), "\"dcl,load\"");
}

#[test]
fn document_ready_state_defaults_loading_and_tracks_setter() {
    let mut rt = rt_with_html("");
    assert_eq!(rt.execute("document.readyState").unwrap(), "\"loading\"");
    rt.set_ready_state("complete");
    assert_eq!(rt.execute("document.readyState").unwrap(), "\"complete\"");
}

// Capstone: the combined Tier 0 surface drives a real (tiny) SPA —
// router + dynamic render via fragments + querySelectorAll/classList +
// history/popstate. Mirrors examples/spa-demo.html.
#[test]
fn end_to_end_mini_spa_routes_and_renders() {
    let mut rt = rt_with_html(
        r#"<body><nav id="nav"><a data-route="/">H</a><a data-route="/users">U</a></nav><main id="app"></main></body>"#,
    );
    rt.set_location_url("https://example.com/");
    rt.execute(
        r#"var app = document.getElementById('app');
               function render() {
                   app.innerHTML = '';
                   var frag = document.createDocumentFragment();
                   var h = document.createElement('h1');
                   h.textContent = (location.pathname === '/users') ? 'Users' : 'Home';
                   frag.appendChild(h);
                   app.appendChild(frag);
                   var links = document.querySelectorAll('#nav a');
                   for (var i = 0; i < links.length; i++) {
                       links[i].classList.toggle(
                           'active', links[i].getAttribute('data-route') === location.pathname
                       );
                   }
               }
               function go(p) { history.pushState({}, '', p); render(); }
               window.addEventListener('popstate', render);
               document.addEventListener('DOMContentLoaded', render);"#,
    )
    .unwrap();
    // Lifecycle boot renders Home.
    rt.dispatch_global_event("document", "DOMContentLoaded");
    assert_eq!(
        rt.execute("document.getElementById('app').innerHTML")
            .unwrap(),
        "\"<h1>Home</h1>\""
    );
    // Route to /users without reload.
    rt.execute("go('/users')").unwrap();
    assert_eq!(
        rt.execute("document.getElementById('app').querySelector('h1').textContent")
            .unwrap(),
        "\"Users\""
    );
    assert_eq!(rt.execute("location.pathname").unwrap(), "\"/users\"");
    assert_eq!(
        rt.execute("document.querySelectorAll('#nav a.active').length")
            .unwrap(),
        "1"
    );
    // Back fires popstate and re-renders Home.
    rt.execute("history.back()").unwrap();
    assert_eq!(
        rt.execute("document.getElementById('app').querySelector('h1').textContent")
            .unwrap(),
        "\"Home\""
    );
}
