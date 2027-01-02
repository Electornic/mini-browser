// `XMLHttpRequest` global (`boot/xhr_boot.js`) — the jQuery-shaped
// surface: `new XMLHttpRequest()`, `open`, `setRequestHeader`, `send`,
// `abort`, `onreadystatechange` / `onload` / `onerror` / `onabort` and
// their `addEventListener` forms.
//
// An asynchronous request (the default) runs on a worker (compat round 7
// 4c — `requests.rs`): `send()` returns at once and the readyState
// transitions (HEADERS_RECEIVED → LOADING → DONE) and `load` / `error`
// come from the event loop when the answer is in. A synchronous one
// (`open(method, url, false)`) still runs inside `send()` through the
// hook below, every event fired by the time it returns:
//   - `__mb_xhr_send_sync(method, url, headers_flat, body)`: URL parse
//     failures throw; a network error returns the sentinel 6-tuple
//     `(false, 0, "", "", "", [])` so the JS side fires `error` instead
//     of throwing — the asynchronous path settles with the same shape.

use super::util::Text;
use std::cell::RefCell;
use std::rc::Rc;

use rquickjs::{
    Ctx, Exception, Result,
    convert::List,
    prelude::{Func, Opt},
};

use super::requests::{ResponseTuple, pair_up, response_tuple};
use crate::net;

pub(super) fn register_xhr(ctx: &Ctx<'_>, location_url: Rc<RefCell<String>>) -> Result<()> {
    ctx.globals().set(
        "__mb_xhr_send_sync",
        Func::from(
            move |ctx: Ctx<'_>,
                  Text(method): Text,
                  Text(url): Text,
                  headers_flat: Vec<String>,
                  Text(body): Text,
                  binary: Opt<bool>|
                  -> Result<ResponseTuple> {
                let url = super::util::resolve_against_document(&location_url.borrow(), &url);
                let parsed_url = net::Url::parse(&url).map_err(|err| {
                    Exception::throw_type(
                        &ctx,
                        &format!("XMLHttpRequest.send: invalid URL: {err:?}"),
                    )
                })?;
                match net::fetch_as(
                    net::RequestKind::Xhr,
                    &parsed_url,
                    &method,
                    &pair_up(&headers_flat),
                    &super::util::body_bytes(&body, binary.0.unwrap_or(false)),
                ) {
                    Ok(result) => Ok(response_tuple(result)),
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
