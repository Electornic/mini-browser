// Compat round 5 step 2a — element interfaces the round-4 diagnosis table
// found missing (docs/compat-round5.md "2단계"):
//
// - `<a>` / `<area>` URL parts (HTMLHyperlinkElementUtils): hani's axios
//   parses URLs with an `<a>` and reads `a.pathname.charAt(0)`. `href` is
//   resolved against the document URL — the same base link navigation
//   uses (`<base>` isn't honoured anywhere in the engine).
// - `<canvas>`: `getContext('2d')` is a context that keeps its state and
//   draws nothing (D10 as changed by the user 2026-12-05 — daum's
//   lottie-player sets `fillStyle` without a null check); every other
//   context id is `null`. `toDataURL` is `"data:,"` (an approximation: the
//   spec gives that only for a 0×0 canvas), `width`/`height` reflect with
//   300×150.
// - `Audio` / `<audio>`: no sound, so `play()` rejects with
//   `NotAllowedError`, the shape an autoplay-blocked browser gives
//   (korea-kr builds `new Audio()` up front).
//
// The wrappers get these prototypes from `element.rs`' `protoFor`.

use std::cell::RefCell;
use std::rc::Rc;

use rquickjs::{Ctx, Result, prelude::Func};

use super::url_api;

pub(super) fn register_html_api(ctx: &Ctx<'_>, location_url: Rc<RefCell<String>>) -> Result<()> {
    let globals = ctx.globals();
    // The parts of `raw` (an `href` attribute) resolved against the
    // document URL, or None when it doesn't parse — the getters then
    // answer "" (and `href` the attribute itself).
    globals.set(
        "__mb_link_parts",
        Func::from(move |raw: String| -> Option<Vec<String>> {
            let base = location_url.borrow();
            url_api::parse(&raw, Some(base.as_str()))
                .or_else(|| url_api::parse(&raw, None))
                .map(|u| url_api::parts(&u))
        }),
    )?;
    globals.set(
        "__mb_link_set",
        Func::from(
            |href: String, which: String, value: String| -> Option<Vec<String>> {
                url_api::set_part(&href, &which, &value)
            },
        ),
    )?;
    ctx.eval::<(), _>(HTML_API_BOOT)
}

const HTML_API_BOOT: &str = include_str!("boot/html_api_boot.js");
