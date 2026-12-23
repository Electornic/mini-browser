//! A panic while a window paints (docs/tabs.md "2b단계"). Apart from the unit
//! tests: it needs the machine's fonts, which are one for the process.

use std::panic::{AssertUnwindSafe, catch_unwind};

use mb_render::layout::Rect;
use mb_render::palette;
use mb_render::render::{DisplayCommand, TextCommand};
use mb_shell::window::Canvas;

#[test]
fn a_panic_while_painting_leaves_no_known_frame() {
    mb_render::font_system::install_fonts(&[]);
    let box_ = DisplayCommand::SolidRect(
        palette::ink(),
        Rect {
            x: 8.0,
            y: 8.0,
            width: 10.0,
            height: 10.0,
        },
    );
    // Text that panics cosmic-text when it wraps.
    let bad = DisplayCommand::Text(TextCommand {
        text: "\u{202b}\u{202a}".repeat(63) + &"aaaa bbbb ".repeat(20),
        x: 0.0,
        y: 0.0,
        color: palette::ink(),
        font_size: 12.0,
        wrap_width: Some(40.0),
        font_family: None,
        font_weight: 400,
        line_height: None,
    });
    let good = [box_];
    let mut canvas = Canvas::default();
    canvas.paint(&good, 64, 48, 1.0);
    canvas.paint(&good, 64, 48, 1.0);
    assert_eq!(canvas.report().rastered, 0);
    let painted = catch_unwind(AssertUnwindSafe(|| {
        canvas.paint(&[bad], 64, 48, 1.0);
    }));
    assert!(painted.is_err());
    // The same list as before the panic: all of it is painted again.
    canvas.paint(&good, 64, 48, 1.0);
    assert_eq!(canvas.report().rastered, 64 * 48);
}
