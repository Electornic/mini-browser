// Small helpers shared across host-API modules.

/// A request URL as the page wrote it, resolved against the document's
/// URL (`fetch('/api')`, `xhr.open('GET', 'data.json')`). Left as written
/// when either side doesn't parse, so the caller's own error stands.
pub(super) fn resolve_against_document(document_url: &str, href: &str) -> String {
    match url::Url::parse(document_url).and_then(|base| base.join(href)) {
        Ok(resolved) => resolved.to_string(),
        Err(_) => href.to_string(),
    }
}

/// A request body as the fetch / XHR boot hands it over (compat round 7
/// 2c): text, sent as UTF-8, or with `binary` a byte string — one char per
/// byte, U+0000–U+00FF — how Blob, buffer and multipart bytes cross
/// without a typed array.
pub(super) fn body_bytes(body: &str, binary: bool) -> Vec<u8> {
    if binary {
        body.chars()
            .map(|c| u8::try_from(c).unwrap_or(b'?'))
            .collect()
    } else {
        body.as_bytes().to_vec()
    }
}
