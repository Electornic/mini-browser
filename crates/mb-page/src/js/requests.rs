// A page's `fetch()` and asynchronous `XMLHttpRequest` off the main thread
// (compat round 7 4c).
//
// Both used to run their HTTP exchange inside the call: a page that asked
// for five JSON files during its load held the first paint for five round
// trips, and a shell frame that fired a polling timer froze for one. Now
// `__mb_net_start` checks the URL (a bad one still throws in the call, as
// before), starts the request on a worker and returns an id; the JS side
// keeps the `fetch` promise / the XHR object under that id. The event loop
// (`JsRuntime::run_network_tasks`, a step of `drain_pending_jobs`) hands
// finished requests back through `__mb_net_settle`:
//   * the probe, the agent and tests (`wait_for_downloads`, as for dynamic
//     scripts — `insertion.rs`) wait at that step for every request in
//     flight and deliver them in the order they were made, so a run gives
//     the same answer every time and everything a load asked for is in
//     when it returns;
//   * the shell delivers the ones that are in, in the order they finished,
//     and keeps drawing frames while any are out.
//
// A synchronous XHR (`open(…, false)`) still runs inside `send()` through
// `__mb_xhr_send_sync` (`xhr.rs`) — the page asked to block.
//
// Every request a page makes passes `__mb_net_start` (and `xhr.rs` for the
// synchronous one): the place a request policy (docs/page-request-policy.md)
// would decide, before anything leaves.

use super::util::Text;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Instant;

use rquickjs::{
    Ctx, Exception, Result,
    convert::List,
    prelude::{Func, Opt},
};

use super::wake::WakeSlot;
use crate::net;

/// What `__mb_net_settle` gets, and the synchronous hooks return:
///
/// (ok, status, its phrase, the address it came from, the body as text, the
/// headers flat, and the body one char per byte when it isn't that text).
pub(super) type ResponseTuple = List<(
    bool,
    u16,
    String,
    String,
    String,
    Vec<String>,
    Option<String>,
)>;

type Answer = std::result::Result<net::FetchResult, net::NetworkError>;

/// One document's requests in flight (lives in its `JsRuntime`).
#[derive(Default)]
pub(super) struct Requests {
    next_id: u32,
    inflight: VecDeque<(u32, mpsc::Receiver<Answer>)>,
}

impl Requests {
    pub(super) fn has_inflight(&self) -> bool {
        !self.inflight.is_empty()
    }

    /// The finished requests: all of them, in the order they were made, as
    /// far as they come before `until` — or the ones already in, in the order
    /// they finished.
    pub(super) fn take_finished(&mut self, until: Option<Instant>) -> Vec<(u32, Answer)> {
        let gone = || Err(net::NetworkError::Io("request worker went away".into()));
        let mut done = Vec::new();
        if let Some(until) = until {
            let mut out = VecDeque::new();
            while let Some((id, receiver)) = self.inflight.pop_front() {
                match receiver.recv_timeout(until.saturating_duration_since(Instant::now())) {
                    Ok(answer) => done.push((id, answer)),
                    Err(mpsc::RecvTimeoutError::Timeout) => out.push_back((id, receiver)),
                    Err(mpsc::RecvTimeoutError::Disconnected) => done.push((id, gone())),
                }
            }
            self.inflight = out;
        } else {
            self.inflight
                .retain(|(id, receiver)| match receiver.try_recv() {
                    Ok(answer) => {
                        done.push((*id, answer));
                        false
                    }
                    Err(mpsc::TryRecvError::Empty) => true,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        done.push((*id, gone()));
                        false
                    }
                });
        }
        done
    }
}

pub(super) type SharedRequests = Rc<RefCell<Requests>>;

/// `(response, error)` for `__mb_net_settle`: a network error is an empty
/// response (the XHR sentinel: status 0, no URL) with the error's text.
pub(super) fn settle_args(answer: Answer) -> (ResponseTuple, String) {
    match answer {
        Ok(result) => (response_tuple(result), String::new()),
        Err(err) => (no_response(), format!("{err:?}")),
    }
}

/// The exchange that came to nothing: status 0, no address.
pub(super) fn no_response() -> ResponseTuple {
    List((
        false,
        0,
        String::new(),
        String::new(),
        String::new(),
        Vec::new(),
        None,
    ))
}

/// A finished exchange as the JS side reads it.
pub(super) fn response_tuple(result: net::FetchResult) -> ResponseTuple {
    let ok = (200..300).contains(&result.response.status_code);
    let headers_flat: Vec<String> = result
        .response
        .headers
        .iter()
        .flat_map(|(n, v)| [n.clone(), v.clone()])
        .collect();
    let (text, bytes) = match String::from_utf8(result.response.body) {
        // (A mark that says it is UTF-8 is no part of the text.)
        Ok(text) => match text.strip_prefix('\u{feff}') {
            Some(rest) => (
                rest.to_string(),
                Some(text.bytes().map(char::from).collect()),
            ),
            None => (text, None),
        },
        Err(other) => (
            String::from_utf8_lossy(
                other
                    .as_bytes()
                    .strip_prefix(b"\xef\xbb\xbf")
                    .unwrap_or(other.as_bytes()),
            )
            .into_owned(),
            Some(other.as_bytes().iter().copied().map(char::from).collect()),
        ),
    };
    List((
        ok,
        result.response.status_code,
        result.response.reason_phrase,
        result.final_url.to_string(),
        text,
        headers_flat,
        bytes,
    ))
}

pub(super) fn register_requests(
    ctx: &Ctx<'_>,
    location_url: Rc<RefCell<String>>,
    requests: SharedRequests,
    wake: WakeSlot,
) -> Result<()> {
    ctx.globals().set(
        "__mb_net_start",
        Func::from(
            move |ctx: Ctx<'_>,
                  Text(kind): Text,
                  Text(url): Text,
                  Text(method): Text,
                  headers_flat: Vec<String>,
                  Text(body): Text,
                  binary: Opt<bool>|
                  -> Result<u32> {
                let (request_kind, what) = if kind == "xhr" {
                    (net::RequestKind::Xhr, "XMLHttpRequest.send")
                } else {
                    (net::RequestKind::Fetch, "fetch")
                };
                // Relative to the document (compat round 4 2b — K7).
                let url = super::util::resolve_against_document(&location_url.borrow(), &url);
                let parsed_url = net::Url::parse(&url).map_err(|err| {
                    Exception::throw_type(&ctx, &format!("{what}: invalid URL: {err:?}"))
                })?;
                let headers = pair_up(&headers_flat);
                let body = super::util::body_bytes(&body, binary.0.unwrap_or(false));
                let (sender, receiver) = mpsc::channel();
                let wake = wake.clone();
                crate::async_runtime::handle().spawn_blocking(move || {
                    let _ = sender.send(net::fetch_as(
                        request_kind,
                        &parsed_url,
                        &method,
                        &headers,
                        &body,
                    ));
                    wake.ring();
                });
                let mut requests = requests.borrow_mut();
                requests.next_id += 1;
                let id = requests.next_id;
                requests.inflight.push_back((id, receiver));
                Ok(id)
            },
        ),
    )
}

pub(super) fn pair_up(flat: &[String]) -> Vec<(String, String)> {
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
