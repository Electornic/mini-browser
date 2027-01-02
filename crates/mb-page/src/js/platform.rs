// Compat round 4 step 2b — platform objects classic scripts expect
// (docs/compat-round4.md "2b"): `matchMedia`, `screen`, `TextEncoder` /
// `TextDecoder`, `structuredClone`, a minimal `IntersectionObserver` and a
// `WebSocket` stub; since round 7 4h also `Range` and an en-US `Intl`.
// (`document.cookie` is `cookie.rs`, `URL` /
// `URLSearchParams` `url_api.rs`.)
//
// Determinism (AGENTS.md): everything reads the engine's own state — the
// viewport the host pushes (`JsRuntime::set_viewport`, the same width and
// page height `@media` evaluates against), the layout rects, the engine
// timer queue. The bootstrap binds every built-in it uses once (compat
// round 3 K3/K4): pages replace `Map`, `Promise`, `setTimeout`.

use super::util::Text;
use std::cell::Cell;
use std::rc::Rc;

use rquickjs::{Ctx, Result, TypedArray, convert::List, prelude::Func};

use crate::css::media::{MediaContext, MediaQueryList};

/// The page area scripts see (`matchMedia`, `screen`), CSS px.
pub(super) type SharedViewport = Rc<Cell<MediaContext>>;

/// `matchMedia(query)`: (matches, the `media` serialisation). An item that
/// doesn't parse serialises as "not all" (CSSOM).
fn match_media(query: &str, viewport: MediaContext) -> (bool, String) {
    let list = MediaQueryList::parse(query);
    let matches = crate::css::media::evaluate(&list, &viewport);
    let items: Vec<String> = split_top_level_commas(query)
        .into_iter()
        .map(|item| {
            let item = item.trim();
            if MediaQueryList::parse(item).invalid_queries() > 0 {
                "not all".to_string()
            } else {
                item.split_whitespace().collect::<Vec<_>>().join(" ")
            }
        })
        .filter(|item| !item.is_empty())
        .collect();
    (matches, items.join(", "))
}

fn split_top_level_commas(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut start) = (0usize, 0usize);
    for (i, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                out.push(&text[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&text[start..]);
    out
}

/// UTF-8 `bytes` as text; none if they are not and that is `fatal`.
fn text_of(bytes: &[u8], fatal: bool, keeps_mark: bool) -> Option<String> {
    let bytes = match bytes.strip_prefix(b"\xef\xbb\xbf") {
        Some(rest) if !keeps_mark => rest,
        _ => bytes,
    };
    match fatal {
        true => std::str::from_utf8(bytes).ok().map(str::to_string),
        false => Some(String::from_utf8_lossy(bytes).into_owned()),
    }
}

pub(super) fn register_platform<'js>(
    ctx: &Ctx<'js>,
    viewport: SharedViewport,
    layout_scroll: Rc<Cell<f32>>,
) -> Result<()> {
    let globals = ctx.globals();
    let vp = viewport.clone();
    globals.set(
        "__mb_match_media",
        Func::from(move |Text(query): Text| -> List<(bool, String)> {
            let (matches, media) = match_media(&query, vp.get());
            List((matches, media))
        }),
    )?;
    globals.set(
        "__mb_viewport",
        Func::from(move || -> Vec<f64> {
            let v = viewport.get();
            vec![v.viewport_width as f64, v.viewport_height as f64]
        }),
    )?;
    // The scroll offset the layout rects were folded against.
    globals.set(
        "__mb_layout_scroll",
        Func::from(move || -> f64 { layout_scroll.get() as f64 }),
    )?;
    globals.set(
        "__mb_text_of",
        Func::from(
            |bytes: TypedArray<'js, u8>, fatal: bool, keeps_mark: bool| {
                // SAFETY: no script runs while the view is held: `text_of` copies
                // the bytes out and calls nothing of the engine's.
                let view = unsafe { bytes.as_bytes() };
                text_of(view.unwrap_or_default(), fatal, keeps_mark)
            },
        ),
    )?;
    ctx.eval::<(), _>(PLATFORM_BOOT)?;
    // `reportError`, `document.fonts`, `getSelection` (compat round 7 3h).
    ctx.eval::<(), _>(PAGE_MISC_BOOT)?;
    // `Range` / `document.createRange()` (compat round 7 4h).
    ctx.eval::<(), _>(RANGE_BOOT)?;
    // `Intl`, en-US only (compat round 7 4h — github's code view).
    ctx.eval::<(), _>(INTL_BOOT)
}

const PLATFORM_BOOT: &str = include_str!("boot/platform_boot.js");
const PAGE_MISC_BOOT: &str = include_str!("boot/page_misc_boot.js");
const RANGE_BOOT: &str = include_str!("boot/range_boot.js");
const INTL_BOOT: &str = include_str!("boot/intl_boot.js");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_media_serialises_invalid_items_as_not_all() {
        let vp = MediaContext::new(800.0, 600.0);
        assert_eq!(
            match_media("(min-width: 600px)", vp),
            (true, "(min-width: 600px)".into())
        );
        assert_eq!(
            match_media("(max-width:   500px),  @x", vp),
            (false, "(max-width: 500px), not all".into())
        );
    }
}
