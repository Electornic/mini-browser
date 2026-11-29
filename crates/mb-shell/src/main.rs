// Binary entry: parse `argv[1]` (if any) as the initial URL, install the
// shared font system, and hand the per-frame closure to `window::run`. All
// real work lives in `mb_runtime::state::BrowserState::display_list`.

use mb_shell::window;

use mb_runtime::profile;
use mb_runtime::state::{install_fonts, load_initial_state};

fn main() {
    let mut browser = load_initial_state();
    install_fonts(&browser.font_data);
    let mut last_font_count = browser.font_data.len();
    // Registering the wake hook on the first frame (not before
    // `window::run`) keeps the EventLoopProxy creation inside the
    // shell — `BrowserState` only sees an `Arc<dyn Fn()>` and stays
    // free of winit dependencies.
    let mut wake_registered = false;

    if let Err(error) = window::run("mini-browser", 800, 600, |frame, input, wake| {
        if !wake_registered {
            browser.set_navigation_wake(wake.as_arc());
            wake_registered = true;
        }
        // Rebuild font cache when navigation loads new fonts. Done before
        // display_list so chrome's caret-width measurement sees the fresh fonts.
        // `install_fonts` rebuilds the shared swash glyph cache atomically
        // with the FontSystem swap, so callers don't need a separate
        // invalidation step.
        if browser.font_data.len() != last_font_count {
            install_fonts(&browser.font_data);
            last_font_count = browser.font_data.len();
        }

        let frame_span = profile::Span::start("frame::total");
        let commands = profile::time_block("frame::display_list", || {
            browser.display_list(frame.width, frame.height, input)
        });
        // Paint straight into the softbuffer surface to skip the
        // intermediate `Vec<u32>` allocation + memcpy that the
        // previous `rasterize` + caller-copy pattern produced
        // every frame.
        profile::time_block("frame::rasterize_into", || {
            frame.present(&commands);
        });
        // The input method: on in a text field / the address bar, off in
        // a password field (compat round 5 1e).
        let ime = browser.ime_request();
        frame.set_ime(
            ime.allowed,
            ime.cursor.map(|r| (r.x, r.y, r.width, r.height)),
        );
        frame_span.end();
        // Caret blink + live JS timers need follow-up frames even
        // with no input. Navigation completion no longer rides here
        // — the worker thread pokes the wake proxy directly when
        // it's done, so the shell sleeps at 0% CPU until then.
        browser.wants_continuous_redraw()
    }) {
        eprintln!("window error: {error}");
    }
}
