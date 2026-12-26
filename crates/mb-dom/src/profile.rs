// Lightweight stderr profiler gated by the `MB_PROFILE` env var so production
// runs and the test suite stay quiet. Set `MB_PROFILE=1` (any non-empty,
// non-"0" value) to enable per-span lines like `[mb-profile] navigation::fetch: 234.12ms`.
//
// Designed for one-shot exploratory measurement, not a long-lived tracing layer
// — no aggregation, no spans nested by context, just "wrap a block, log its
// elapsed time when enabled".

use std::cell::Cell;
use std::sync::OnceLock;
use std::time::Instant;

static ENABLED: OnceLock<bool> = OnceLock::new();

pub fn enabled() -> bool {
    *ENABLED.get_or_init(|| {
        std::env::var("MB_PROFILE")
            .map(|v| !v.is_empty() && v != "0")
            .unwrap_or(false)
    })
}

thread_local! {
    static HIDE_DETAILS: Cell<bool> = const { Cell::new(false) };
}

/// Leave the details out on this thread (they can quote the page: a script's
/// address, an element's id), or not. What it was before.
pub fn hide_details(hide: bool) -> bool {
    HIDE_DETAILS.replace(hide)
}

pub fn details_hidden() -> bool {
    HIDE_DETAILS.get()
}

/// Run `f` and, when profiling is enabled, print a `[mb-profile] <label>: X.XXms`
/// line to stderr afterward. The label is `'static` so it cost-free when
/// profiling is off — the closure runs through the same path either way.
pub fn time_block<R>(label: &'static str, f: impl FnOnce() -> R) -> R {
    if !enabled() {
        return f();
    }
    let start = Instant::now();
    let result = f();
    let elapsed = start.elapsed();
    eprintln!(
        "[mb-profile] {}: {:.2}ms",
        label,
        elapsed.as_secs_f64() * 1000.0
    );
    result
}

/// [`time_block`] with a detail after the time —
/// `[mb-profile] <label>: X.XXms <detail>`. `detail` runs only when
/// profiling is on, so a dynamic string (a script URL) costs nothing
/// otherwise. The label stays `'static` so lines aggregate by it.
pub fn time_block_detail<R>(
    label: &'static str,
    detail: impl FnOnce() -> String,
    f: impl FnOnce() -> R,
) -> R {
    if !enabled() {
        return f();
    }
    let start = Instant::now();
    let result = f();
    let elapsed = start.elapsed();
    eprintln!(
        "[mb-profile] {}: {:.2}ms {}",
        label,
        elapsed.as_secs_f64() * 1000.0,
        if details_hidden() {
            String::new()
        } else {
            detail()
        }
    );
    result
}

/// `url` without its query (`?…`), fragment kept — profile lines name
/// scripts by URL, and URL logs leave the query out (tokens live there).
/// `https://a.test/x.js?v=1#inline-0` → `https://a.test/x.js#inline-0`.
pub fn url_without_query(url: &str) -> String {
    let hash = url.find('#').unwrap_or(url.len());
    match url[..hash].find('?') {
        Some(q) => format!("{}{}", &url[..q], &url[hash..]),
        None => url.to_string(),
    }
}

/// Manual span for cases where `time_block` doesn't fit (e.g. the timed work
/// spans multiple borrows and rearranging it under a closure would be
/// awkward). Caller is responsible for calling `.end()`; dropping without
/// `.end()` is a silent no-op so early returns don't log misleading totals.
pub struct Span {
    label: &'static str,
    start: Instant,
}

impl Span {
    pub fn start(label: &'static str) -> Self {
        Self {
            label,
            start: Instant::now(),
        }
    }

    pub fn end(self) {
        if enabled() {
            eprintln!(
                "[mb-profile] {}: {:.2}ms",
                self.label,
                self.start.elapsed().as_secs_f64() * 1000.0
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::url_without_query;

    #[test]
    fn profile_script_labels_drop_the_query_but_keep_the_fragment() {
        assert_eq!(
            url_without_query("https://a.test/x.js"),
            "https://a.test/x.js"
        );
        assert_eq!(
            url_without_query("https://a.test/x.js?token=s3cret"),
            "https://a.test/x.js"
        );
        assert_eq!(
            url_without_query("https://a.test/p?q=1#inline-2"),
            "https://a.test/p#inline-2"
        );
        // A `?` inside the fragment is not a query.
        assert_eq!(
            url_without_query("https://a.test/p#a?b"),
            "https://a.test/p#a?b"
        );
    }
}
