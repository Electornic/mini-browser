// Binary entry: parse `argv[1]` (if any) as the initial URL, load it, and
// hand the per-frame closure to `window::run_tabs`: the input goes through
// the tabs, and the one in front is run and drawn.
// All real work lives in `mb_page::state::BrowserState::display_list`.

use mb_shell::window;

use mb_page::profile;
use mb_page::state::{Tabs, discard, load_initial_state, new_tab};

fn main() {
    let mut tabs = Tabs::new(load_initial_state(), new_tab);
    // Registering the wake hook on the first frame (not before
    // `window::run_tabs`) keeps the EventLoopProxy creation inside the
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

    let run = window::run_tabs("mini-browser", 800, 600, |frame, input, wake| {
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
        let frame_span = profile::Span::start("frame::total");
        // Runs the page in front and draws it: only what changed since the
        // last presented frame (nothing for an unchanged list, the caret's
        // area for a blink; a scroll moves the pixels and rasters the
        // uncovered band).
        let size = (frame.width, frame.height);
        let clock_ms = frame.clock_ms;
        let shown = tabs.frame(size, clock_ms, &input, &mut |scene| {
            profile::time_block("frame::rasterize_into", || frame.present_scene(scene));
        });
        if (routed.switched || shown.crashed) && input.ime.is_empty() {
            frame.restart_ime();
        }
        // The pages of closed tabs, and the view a rebuild let go of (compat
        // round 8 1d, 1d′).
        for mut closed in tabs.take_closed() {
            if let Some(view) = closed.take_view() {
                free(view, frame);
            }
            frame.after_present(move || discard(closed));
        }
        if let Some(retired) = shown.retired {
            free(retired, frame);
        }
        // The input method: on in a text field / the address bar, off in
        // a password field (compat round 5 1e).
        let ime = shown.ime;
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
        shown.next.into()
    });
    if let Err(error) = run {
        eprintln!("window error: {error}");
    }
}
