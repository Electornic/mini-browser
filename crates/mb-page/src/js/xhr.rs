// Synchronous-under-the-hood `XMLHttpRequest` global. The toy keeps
// the public surface jQuery-shaped — `new XMLHttpRequest()`, `open`,
// `setRequestHeader`, `send`, `onreadystatechange` / `onload` /
// `onerror` — but performs the HTTP exchange inline inside `send()`.
// Once `send` returns, the readyState transitions
// (HEADERS_RECEIVED → LOADING → DONE) have already happened and every
// event has fired.
//
// Implementation split (mirrors fetch.rs):
//   - Rust hook `__mb_xhr_send_sync(method, url, headers_flat, body)`
//     calls `net::fetch_with_request`. URL parse failures throw; a
//     network error after open returns a sentinel 6-tuple
//     `(false, 0, "", "", "", [])` so the JS side can fire `error`
//     instead of throwing — same "request error" steps the boa bridge
//     followed.
//   - JS-side `XMLHttpRequest` class: per-instance closure state for
//     readyState / headers / response, fires events through both
//     property-style handlers (`xhr.onload = ...`) and
//     `addEventListener` registrations.

use std::cell::RefCell;
use std::rc::Rc;

use rquickjs::{
    Ctx, Exception, Result,
    convert::List,
    prelude::{Func, Opt},
};

use crate::net;

// Same shape as fetch.rs's return tuple — `List` surfaces as a JS Array
// the JS-side bootstrap destructures.
type XhrSendTuple = List<(bool, u16, String, String, String, Vec<String>)>;

pub(super) fn register_xhr(ctx: &Ctx<'_>, location_url: Rc<RefCell<String>>) -> Result<()> {
    ctx.globals().set(
        "__mb_xhr_send_sync",
        Func::from(
            move |ctx: Ctx<'_>,
                  method: String,
                  url: String,
                  headers_flat: Vec<String>,
                  body: String,
                  binary: Opt<bool>|
                  -> Result<XhrSendTuple> {
                // Relative to the document (compat round 4 2b — K7).
                let url = super::util::resolve_against_document(&location_url.borrow(), &url);
                let parsed_url = net::Url::parse(&url).map_err(|err| {
                    Exception::throw_type(
                        &ctx,
                        &format!("XMLHttpRequest.send: invalid URL: {err:?}"),
                    )
                })?;
                let headers: Vec<(String, String)> = headers_flat
                    .chunks(2)
                    .filter_map(|c| {
                        if c.len() == 2 {
                            Some((c[0].clone(), c[1].clone()))
                        } else {
                            None
                        }
                    })
                    .collect();
                match net::fetch_as(
                    net::RequestKind::Xhr,
                    &parsed_url,
                    &method,
                    &headers,
                    &super::util::body_bytes(&body, binary.0.unwrap_or(false)),
                ) {
                    Ok(result) => {
                        let ok = (200..300).contains(&result.response.status_code);
                        let status_text = result.response.reason_phrase.clone();
                        let response_text =
                            String::from_utf8_lossy(&result.response.body).into_owned();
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
                    }
                    // "Request error" sentinel — JS side maps this to
                    // status=0 + DONE state + 'error' event, no throw.
                    Err(_) => Ok(List((
                        false,
                        0u16,
                        String::new(),
                        String::new(),
                        String::new(),
                        Vec::new(),
                    ))),
                }
            },
        ),
    )?;
    ctx.eval::<(), _>(XHR_BOOT)?;
    Ok(())
}

const XHR_BOOT: &str = include_str!("boot/xhr_boot.js");
