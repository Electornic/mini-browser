use super::*;

// -------- compat round 7 stage 2: web data objects --------

#[test]
fn blob_joins_string_buffer_view_and_blob_parts() {
    let mut rt = fresh();
    rt.execute(
        r#"var inner = new Blob(['xy']);
           var b = new Blob(['한', new Uint8Array([65, 66]).buffer,
                             new Uint8Array([0, 67, 68, 0]).subarray(1, 3), inner],
                            { type: 'Text/Plain' });
           var out = {};
           b.text().then(function (t) { out.text = t; });
           b.arrayBuffer().then(function (ab) { out.bytes = Array.from(new Uint8Array(ab)).join(); });"#,
    )
    .unwrap();
    // "한" is three UTF-8 bytes.
    assert_eq!(rt.execute("b.size").unwrap(), "9");
    assert_eq!(rt.execute("b.type").unwrap(), "\"text/plain\"");
    assert_eq!(rt.execute("out.text").unwrap(), "\"한ABCDxy\"");
    assert_eq!(
        rt.execute("out.bytes").unwrap(),
        "\"237,149,156,65,66,67,68,120,121\""
    );
    assert_eq!(
        rt.execute("Object.prototype.toString.call(b) + (b instanceof Blob)")
            .unwrap(),
        "\"[object Blob]true\""
    );
}

#[test]
fn blob_slice_and_type_rules() {
    let mut rt = fresh();
    rt.execute(
        r#"var b = new Blob(['abcdef'], { type: 'badétype' });
           var s = b.slice(-4, -1, 'X/Y');
           var out = {};
           s.text().then(function (t) { out.t = t; });
           var empty = b.slice(4, 2);"#,
    )
    .unwrap();
    assert_eq!(rt.execute("b.type").unwrap(), "\"\"");
    assert_eq!(rt.execute("s.size + s.type").unwrap(), "\"3x/y\"");
    assert_eq!(rt.execute("out.t").unwrap(), "\"cde\"");
    assert_eq!(rt.execute("empty.size").unwrap(), "0");
    assert_eq!(rt.execute("new Blob().size").unwrap(), "0");
    let err = rt.execute("new Blob('abc')").unwrap_err();
    assert!(err.contains("sequence"), "got: {err}");
    let err = rt.execute("Blob(['a'])").unwrap_err();
    assert!(err.contains("new"), "got: {err}");
}

#[test]
fn file_is_a_named_blob() {
    let mut rt = fresh();
    rt.execute(r#"var f = new File(['hi'], 'a.txt', { type: 'text/plain', lastModified: 42 });"#)
        .unwrap();
    assert_eq!(
        rt.execute(
            "[f.name, f.size, f.type, f.lastModified, f instanceof Blob, f instanceof File].join()"
        )
        .unwrap(),
        "\"a.txt,2,text/plain,42,true,true\""
    );
    assert_eq!(
        rt.execute("Object.prototype.toString.call(f)").unwrap(),
        "\"[object File]\""
    );
    let err = rt.execute("new File(['x'])").unwrap_err();
    assert!(err.contains("2 arguments"), "got: {err}");
}

#[test]
fn form_data_from_a_form_matches_the_submission_set() {
    let mut rt = rt_with_html(
        r#"<html><body>
           <form id="f">
             <input name="q" value="안녕">
             <input name="skip" value="x" disabled>
             <input type="checkbox" name="c" checked>
             <input type="checkbox" name="u">
             <textarea name="t">body</textarea>
             <select name="s"><option>a</option><option selected value="B">b</option></select>
             <button id="go" name="go" value="1">Go</button>
             <button id="plain" type="button">x</button>
           </form>
           <form id="other"><button id="far" name="far">x</button></form>
           <div id="d"></div>
           </body></html>"#,
    );
    let f = "document.getElementById('f')";
    assert_eq!(
        rt.execute(&format!(
            "Array.from(new FormData({f})).map(function (e) {{ return e.join('='); }}).join('&')"
        ))
        .unwrap(),
        "\"q=안녕&c=on&t=body&s=B\""
    );
    // The submitter's name / value join where it stands (round 7 1a).
    assert_eq!(
        rt.execute(&format!(
            "new FormData({f}, document.getElementById('go')).getAll('go').join()"
        ))
        .unwrap(),
        "\"1\""
    );
    let err = rt
        .execute("new FormData(document.getElementById('d'))")
        .unwrap_err();
    assert!(err.contains("HTMLFormElement"), "got: {err}");
    let err = rt
        .execute(&format!(
            "new FormData({f}, document.getElementById('plain'))"
        ))
        .unwrap_err();
    assert!(err.contains("not a submit button"), "got: {err}");
    let err = rt
        .execute(&format!(
            "new FormData({f}, document.getElementById('far'))"
        ))
        .unwrap_err();
    assert!(err.contains("NotFoundError"), "got: {err}");
}

#[test]
fn form_data_entry_list_methods() {
    let mut rt = fresh();
    rt.execute(
        r#"var d = new FormData();
           d.append('a', 1); d.append('b', '2'); d.append('a', '3');
           d.set('b', 'x'); d.append('b', 'y'); d.set('b', 'z');
           var seen = [];
           d.forEach(function (v, k) { seen.push(k + ':' + v); });
           var blob = new Blob(['hi'], { type: 'text/plain' });
           d.append('f', blob); d.append('g', blob, 'n.txt');"#,
    )
    .unwrap();
    assert_eq!(rt.execute("seen.join()").unwrap(), "\"a:1,b:z,a:3\"");
    assert_eq!(
        rt.execute("[d.get('a'), d.getAll('a').join('|'), d.has('b'), d.get('nope')].join()")
            .unwrap(),
        "\"1,1|3,true,\""
    );
    assert_eq!(
        rt.execute(
            "[d.get('f') instanceof File, d.get('f').name, d.get('f').type, d.get('g').name].join()"
        )
        .unwrap(),
        "\"true,blob,text/plain,n.txt\""
    );
    rt.execute("d.delete('a')").unwrap();
    assert_eq!(
        rt.execute("Array.from(d.keys()).join() + '/' + Object.prototype.toString.call(d)")
            .unwrap(),
        "\"b,f,g/[object FormData]\""
    );
    let err = rt.execute("d.append('x', 'v', 'name')").unwrap_err();
    assert!(err.contains("Blob"), "got: {err}");
    let err = rt.execute("d.append('x')").unwrap_err();
    assert!(err.contains("2 arguments"), "got: {err}");
}
