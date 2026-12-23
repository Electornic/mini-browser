// Binary entry: parse `argv[1]` (if any) as the initial URL, load it, and
// hand the per-frame closure to `window::run_with`: the input goes through
// the tabs, and the one in front is run and drawn.
// All real work lives in `mb_page::state::BrowserState::display_list`.

use mb_shell::window;

use mb_page::profile;
use mb_page::state::{Tabs, load_initial_state, new_tab};

fn main() {
    let mut tabs = Tabs::new(load_initial_state(), new_tab);
    // Registering the wake hook on the first frame (not before
    // `window::run_with`) keeps the EventLoopProxy creation inside the
    // shell — the tabs only see an `Arc<dyn Fn()>` and stay
    // free of winit dependencies.
    let mut wake_registered = false;
    // Frees the views rebuilds let go of, off the frame's thread (compat
    // round 8 1d′ — enwiki ~34 ms, daum ~28 ms a rebuilt frame that the
    // next frame used to wait for). A view still shared, or a failed send,
    // is freed after the frame is presented, as before.
    let (retired_views, freeing) = std::sync::mpsc::channel::<mb_page::view::DocumentView>();
    let freer = std::thread::Builder::new()
        .name("view-free".into())
        .spawn(move || {
            for view in freeing {
                drop(view);
            }
        })
        .ok();

    // Free a view on the freeing thread, or once the frame is shown.
    let free = move |view: std::rc::Rc<mb_page::view::DocumentView>, frame: &mut window::Frame| {
        match std::rc::Rc::try_unwrap(view) {
            Ok(view) if freer.is_some() => {
                if let Err(unsent) = retired_views.send(view) {
                    frame.after_present(move || drop(unsent.0));
                }
            }
            Ok(view) => frame.after_present(move || drop(view)),
            Err(shared) => frame.after_present(move || drop(shared)),
        }
    };

    // Escape is the page's: with several tabs open, one key must not close
    // them all.
    let escape_quits = false;
    let run = window::run_with(
        "mini-browser",
        800,
        600,
        escape_quits,
        |frame, input, wake| {
            if !wake_registered {
                tabs.session().set_wake(wake.as_arc());
                wake_registered = true;
            }
            let mut input = input.clone();
            let routed = tabs.route(&mut input, frame.width);
            if routed.close_window {
                frame.close_window();
                return window::NextFrame::Idle;
            }
            if routed.switched && input.ime.is_empty() {
                frame.restart_ime();
            }
            for mut closed in tabs.take_closed() {
                if let Some(view) = closed.take_view() {
                    free(view, frame);
                }
                frame.after_present(move || drop(closed));
            }
            let browser = tabs.front_mut();
            let frame_span = profile::Span::start("frame::total");
            // The caret blinks by the window's clock: frames come only when
            // something is due (see the return value), not 60 times a second.
            browser.set_caret_clock(frame.clock_ms);
            let built = std::time::Instant::now();
            let scene = profile::time_block("frame::display_list", || {
                browser.display_scene(frame.width, frame.height, &input)
            });
            // A wheel step's hover hold counts from here (compat round 7 4a).
            browser.set_frame_built_clock(frame.clock_ms + built.elapsed().as_millis() as u64);
            // Repaints only what changed since the last presented frame
            // (nothing for an unchanged list, the caret's area for a blink; a
            // scroll moves the pixels and rasters the uncovered band).
            profile::time_block("frame::rasterize_into", || {
                frame.present_scene(&scene);
            });
            // The view a rebuild let go of (compat round 8 1d, 1d′).
            if let Some(retired) = browser.take_retired_view() {
                free(retired, frame);
            }
            // The input method: on in a text field / the address bar, off in
            // a password field (compat round 5 1e).
            let ime = browser.ime_request();
            frame.set_ime(
                ime.allowed,
                ime.cursor.map(|r| (r.x, r.y, r.width, r.height)),
            );
            frame_span.end();
            // Caret blink + live JS timers need follow-up frames even
            // with no input — at the next toggle / deadline, not every
            // frame. Navigation completion no longer rides here — the
            // worker thread pokes the wake proxy directly when it's done,
            // so the shell sleeps at 0% CPU until then.
            browser.next_frame_delay(frame.clock_ms).into()
        },
    );
    if let Err(error) = run {
        eprintln!("window error: {error}");
    }
}
