// Browser-style `fetch(url, init?)` global. Wraps `crate::net` (which
// is synchronous) inside a JS-side `Promise` so the surface mirrors a
// real browser: `fetch(url).then(r => r.text())` and `await fetch(url)`
// both work.
//
// Async-ness is approximated — the HTTP exchange runs on the main
// thread inside the call and we resolve the returned Promise with an
// already-built Response. That blocks the UI for the duration of a
// request, fine for a toy and the same trade-off the boa version made.
//
// Implementation split:
//   - Rust hook `__mb_fetch_sync(url, method, headers_flat, body)`
//     does the actual round-trip via `net::fetch_with_request`. Throws
//     on URL parse failure / network failure (rquickjs converts the
//     Err to a JS exception that the JS-side `try/catch` catches).
//     Returns a 6-tuple (rquickjs IntoJs maps it to a JS Array):
//     `(ok, status, statusText, finalUrl, body, headers_flat)`.
//   - JS-side `fetch` global: parses init, calls the hook, wraps the
//     tuple into a Response object with `.text()` / `.json()` Promise-
//     returning methods (the body reads once — `bodyUsed`; `body` is
//     `streams.rs`'s). Errors from the hook propagate through
//     `Promise.reject`.

use std::cell::RefCell;
use std::rc::Rc;

use rquickjs::{
    Ctx, Exception, Result,
    convert::List,
    prelude::{Func, Opt},
};

use crate::net;

// rquickjs IntoJs is implemented for `List<(...)>` (which surfaces as a
// JS Array), not for plain tuples — wrap the 6-field result through
// `List` so the JS wrapper can destructure positionally.
type FetchTuple = List<(bool, u16, String, String, String, Vec<String>)>;

pub(super) fn register_fetch(ctx: &Ctx<'_>, location_url: Rc<RefCell<String>>) -> Result<()> {
    ctx.globals().set(
        "__mb_fetch_sync",
        Func::from(
            move |ctx: Ctx<'_>,
                  url: String,
                  method: String,
                  headers_flat: Vec<String>,
                  body: String,
                  binary: Opt<bool>|
                  -> Result<FetchTuple> {
                // Relative to the document (compat round 4 2b — K7).
                let url = super::util::resolve_against_document(&location_url.borrow(), &url);
                let parsed_url = net::Url::parse(&url).map_err(|err| {
                    Exception::throw_type(&ctx, &format!("fetch: invalid URL: {err:?}"))
                })?;
                let headers = pair_up(&headers_flat);
                let result = net::fetch_as(
                    net::RequestKind::Fetch,
                    &parsed_url,
                    &method,
                    &headers,
                    &super::util::body_bytes(&body, binary.0.unwrap_or(false)),
                )
                .map_err(|err| {
                    Exception::throw_type(&ctx, &format!("fetch: network error: {err:?}"))
                })?;
                let ok = (200..300).contains(&result.response.status_code);
                let status_text = result.response.reason_phrase.clone();
                let response_text = String::from_utf8_lossy(&result.response.body).into_owned();
                let final_url = result.final_url.to_string();
                let response_headers_flat: Vec<String> = result
                    .response
                    .headers
                    .iter()
                    .flat_map(|(n, v)| [n.clone(), v.clone()])
                    .collect();
                Ok(List((
                    ok,
                    result.response.status_code,
                    status_text,
                    final_url,
                    response_text,
                    response_headers_flat,
                )))
            },
        ),
    )?;
    ctx.eval::<(), _>(FETCH_BOOT)?;
    Ok(())
}

fn pair_up(flat: &[String]) -> Vec<(String, String)> {
    flat.chunks(2)
        .filter_map(|c| {
            if c.len() == 2 {
                Some((c[0].clone(), c[1].clone()))
            } else {
                None
            }
        })
        .collect()
}

const FETCH_BOOT: &str = include_str!("boot/fetch_boot.js");
