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
