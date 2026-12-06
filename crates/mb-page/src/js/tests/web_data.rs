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
