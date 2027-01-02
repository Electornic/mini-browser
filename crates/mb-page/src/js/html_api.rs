// Compat round 5 step 2a — element interfaces the round-4 diagnosis table
// found missing (docs/compat-round5.md "2단계"):
//
// - `<a>` / `<area>` URL parts (HTMLHyperlinkElementUtils): hani's axios
//   parses URLs with an `<a>` and reads `a.pathname.charAt(0)`. `href` is
//   resolved against the document URL — the same base link navigation
//   uses (`<base>` isn't honoured anywhere in the engine).
// - `<canvas>` lives in `canvas.rs`.
// - `Audio` / `<audio>`: no sound, so `play()` rejects with
//   `NotAllowedError`, the shape an autoplay-blocked browser gives
//   (korea-kr builds `new Audio()` up front).
//
// The wrappers get these prototypes from `element.rs`' `protoFor`.

use super::util::Text;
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
        Func::from(move |Text(raw): Text| -> Option<Vec<String>> {
            let base = location_url.borrow();
            url_api::parse(&raw, Some(base.as_str()))
                .or_else(|| url_api::parse(&raw, None))
                .map(|u| url_api::parts(&u))
        }),
    )?;
    globals.set(
        "__mb_link_set",
        Func::from(
            |Text(href): Text, Text(which): Text, Text(value): Text| -> Option<Vec<String>> {
                url_api::set_part(&href, &which, &value)
            },
        ),
    )?;
    ctx.eval::<(), _>(HTML_API_BOOT)
}

const HTML_API_BOOT: &str = include_str!("boot/html_api_boot.js");
