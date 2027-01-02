use super::path::Arc as EllipseArc;
use super::picture::Source;
use super::shadow::Shadow;
use super::style::{Gradient, GradientShape, parse_color, serialize_color};
use super::text::{Font, Spacing};
use super::*;
use crate::resource::Pixels;
use std::cell::RefCell;

const RED: Color = Color {
    r: 255,
    g: 0,
    b: 0,
    a: 255,
};
const BLUE: Color = Color {
    r: 0,
    g: 0,
    b: 255,
    a: 255,
};

fn node() -> NodeId {
    NodeId::from_raw(7)
}

fn store(width: u32, height: u32) -> CanvasStore {
    let mut store = CanvasStore::default();
    store.open(node(), (width, height), false);
    store
}

fn pixel(canvas: &Canvas2d, x: i64, y: i64) -> [u8; 4] {
    canvas.read_pixels(x, y, 1, 1).try_into().unwrap()
}

#[test]
fn fills_strokes_and_clears_rectangles_through_the_transform() {
    let mut store = store(40, 20);
    let canvas = store.surface(node()).unwrap();
    canvas.set_paint(PaintSlot::Fill, Paint::Color(RED));
    canvas.state.matrix = Matrix([2.0, 0.0, 0.0, 2.0, 4.0, 0.0]);
    canvas.fill_rect(0.0, 0.0, 5.0, 5.0);
    assert_eq!(pixel(canvas, 3, 0), [0; 4]);
    assert_eq!(pixel(canvas, 4, 0), [255, 0, 0, 255]);
    assert_eq!(pixel(canvas, 13, 9), [255, 0, 0, 255]);
    assert_eq!(pixel(canvas, 14, 9), [0; 4]);

    canvas.set_paint(PaintSlot::Stroke, Paint::Color(BLUE));
    canvas.stroke_rect(8.0, 2.0, 6.0, 6.0);
    // The pen is scaled too: 2px around the edge at x = 20.
    assert_eq!(pixel(canvas, 19, 10), [0, 0, 255, 255]);
    assert_eq!(pixel(canvas, 20, 10), [0, 0, 255, 255]);
    assert_eq!(pixel(canvas, 22, 10), [0; 4]);

    canvas.state.alpha = 0.0;
    canvas.clear_rect(0.0, 0.0, 1.0, 1.0);
    assert_eq!(pixel(canvas, 4, 0), [0; 4]);
    assert_eq!(pixel(canvas, 6, 0), [255, 0, 0, 255]);
}

#[test]
fn a_frame_keeps_its_bitmap_while_the_page_draws_on() {
    let mut store = store(4, 4);
    let mut command = [DisplayCommand::Canvas(crate::render::CanvasCommand {
        node: node(),
        rect: crate::layout::Rect {
            x: 0.0,
            y: 0.0,
            width: 4.0,
            height: 4.0,
        },
        opacity: 1.0,
        bitmap: None,
    })];
    store.surface(node()).unwrap().fill_rect(0.0, 0.0, 4.0, 4.0);
    fill_bitmaps(&mut command, &store);
    let first = command.clone();
    fill_bitmaps(&mut command, &store);
    assert_eq!(command, first, "nothing drawn since: the same frame");

    let canvas = store.surface(node()).unwrap();
    canvas.set_paint(PaintSlot::Fill, Paint::Color(RED));
    canvas.fill_rect(0.0, 0.0, 4.0, 4.0);
    fill_bitmaps(&mut command, &store);
    assert_ne!(command, first);
    let shown = |commands: &[DisplayCommand]| crate::render::rasterize(commands, 4, 4)[0];
    assert_eq!(shown(&first), 0x000000);
    assert_eq!(shown(&command), 0xFF0000);
}

#[test]
fn writing_a_size_starts_the_canvas_over() {
    let mut store = store(10, 10);
    let canvas = store.surface(node()).unwrap();
    canvas.save();
    canvas.state.line.width = 9.0;
    canvas.fill_rect(0.0, 0.0, 10.0, 10.0);
    assert!(store.has_bitmaps());
    assert!(store.resize(node(), (10, 10)));
    assert!(!store.has_bitmaps());
    let canvas = store.get(node()).unwrap();
    assert_eq!(pixel(canvas, 1, 1), [0; 4]);
    assert_eq!(canvas.state.line.width, 1.0);
    assert!(!store.resize(NodeId::from_raw(8), (1, 1)));
}

#[test]
fn canvases_past_the_limits_draw_nothing() {
    let mut store = CanvasStore::default();
    for (id, size) in [
        (1, (MAX_CANVAS_SIDE + 1, 1)),
        (2, (5000, 5000)),
        (3, (0, 9)),
    ] {
        store.open(NodeId::from_raw(id), size, false);
        assert!(store.surface(NodeId::from_raw(id)).is_none(), "{size:?}");
    }
    assert!(store.take_first_refusal());
    assert!(!store.take_first_refusal(), "said once");
    // Together: three of the largest, not a fourth.
    for id in 10..14 {
        store.open(NodeId::from_raw(id), (4096, 4096), false);
        assert_eq!(store.surface(NodeId::from_raw(id)).is_some(), id < 13);
    }
    // One given back makes room.
    store.resize(NodeId::from_raw(10), (0, 0));
    assert!(store.surface(NodeId::from_raw(13)).is_some());
}

#[test]
fn scratch_canvases_outside_the_document_give_way_the_longest_unused_first() {
    let mut document = Document::new();
    let shown = document.create_element("canvas", Default::default());
    document.append_root(shown);
    let scratch: Vec<NodeId> = (0..3)
        .map(|_| document.create_element("canvas", Default::default()))
        .collect();
    let mut store = CanvasStore::default();
    for &id in [shown].iter().chain(&scratch) {
        store.open(id, (4096, 4096), false);
    }
    for id in [shown, scratch[0], scratch[1]] {
        store.make_room(&document, id);
        store.surface(id).unwrap();
    }
    store.surface(scratch[0]).unwrap();
    store.make_room(&document, scratch[2]);
    assert!(store.surface(scratch[2]).is_some());
    let kept = |id| store.bitmap(id).is_some();
    assert!(kept(shown) && kept(scratch[0]) && !kept(scratch[1]));
    assert!(!store.take_first_refusal());
}

/// Canvases that a page made, clipped and forgot hold no clip that another
/// one needs.
#[test]
fn clips_of_canvases_outside_the_document_give_way() {
    let mut document = Document::new();
    let mut store = CanvasStore::default();
    let path = |size: f64| {
        let mut path = CanvasPath::default();
        path.rect(&Matrix::IDENTITY, (0.0, 0.0), (size, size));
        path
    };
    let many = 2 * MAX_CLIP_PIXELS / MAX_CANVAS_PIXELS;
    let shown = document.create_element("canvas", Default::default());
    document.append_root(shown);
    let mut all = vec![shown];
    for _ in 0..many {
        all.push(document.create_element("canvas", Default::default()));
    }
    for &id in &all {
        store.open(id, (4096, 4096), false);
        store.make_room(&document, id);
        store.make_clip_room(&document, id);
        let canvas = store.surface(id).unwrap();
        canvas.save();
        canvas.clip(&path(10.0), false);
        canvas.fill_rect(0.0, 0.0, 20.0, 20.0);
        assert_eq!(pixel(canvas, 5, 5), [0, 0, 0, 255]);
        assert_eq!(pixel(canvas, 15, 5), [0; 4]);
    }
    // Nothing is drawn through one that gave way, until it is taken back.
    store.make_room(&document, all[1]);
    let canvas = store.surface(all[1]).unwrap();
    canvas.fill_rect(0.0, 0.0, 20.0, 20.0);
    assert_eq!(pixel(canvas, 5, 5), [0; 4]);
    canvas.restore();
    canvas.fill_rect(0.0, 0.0, 20.0, 20.0);
    assert_eq!(pixel(canvas, 15, 5), [0, 0, 0, 255]);
    // The one on the page keeps its own.
    let canvas = store.surface(shown).unwrap();
    canvas.clear_rect(0.0, 0.0, 20.0, 20.0);
    canvas.fill_rect(0.0, 0.0, 20.0, 20.0);
    assert_eq!(pixel(canvas, 5, 5), [0, 0, 0, 255]);
    assert_eq!(pixel(canvas, 15, 5), [0; 4]);
}

#[test]
fn many_pieces_of_a_picture_are_found_again_at_once() {
    let sheet = picture(512, 512, |x, y| (x * y) as u32);
    let mut store = store(16, 16);
    let started = std::time::Instant::now();
    for _ in 0..2 {
        for n in 0..60_000_u32 {
            let (x, y) = (f64::from(n % 500), f64::from(n / 500));
            store.draw_image(node(), &sheet, [x, y, 2.0, 2.0], [0.0, 0.0, 2.0, 2.0]);
        }
    }
    let took = started.elapsed();
    assert!(took.as_secs() < 12, "{took:?}");
}

#[test]
fn nested_clips_past_the_budget_let_nothing_through() {
    let mut store = store(4096, 4096);
    let canvas = store.surface(node()).unwrap();
    let mut all = CanvasPath::default();
    all.rect(&Matrix::IDENTITY, (0.0, 0.0), (4096.0, 4096.0));
    let depth = MAX_CLIP_PIXELS / MAX_CANVAS_PIXELS + 3;
    for _ in 0..depth {
        canvas.save();
        canvas.clip(&all, false);
    }
    assert_eq!(canvas.clip_pixels.get(), MAX_CLIP_PIXELS);
    canvas.fill_rect(0.0, 0.0, 1.0, 1.0);
    assert_eq!(pixel(canvas, 0, 0), [0; 4]);
    for _ in 0..depth {
        canvas.restore();
    }
    assert_eq!(canvas.clip_pixels.get(), 0);
    canvas.fill_rect(0.0, 0.0, 1.0, 1.0);
    assert_eq!(pixel(canvas, 0, 0), [0, 0, 0, 255]);
}

/// `width` × `height` opaque pixels, each `color(x, y)`.
fn picture(width: usize, height: usize, color: impl Fn(usize, usize) -> u32) -> Source {
    let pixels: Vec<u32> = (0..width * height)
        .map(|i| color(i % width, i / width))
        .collect();
    let size = (width as f64, height as f64);
    Source::picture(Pixels::opaque(width, &pixels).unwrap(), size, true).unwrap()
}

#[test]
fn a_cut_picture_takes_no_colour_from_its_neighbours() {
    // A sprite sheet: 4px red, 4px blue.
    let sheet = picture(8, 4, |x, _| if x < 4 { 0xff0000 } else { 0x0000ff });
    let mut store = store(64, 64);
    store.draw_image(node(), &sheet, [0.0, 0.0, 4.0, 4.0], [0.0, 0.0, 64.0, 64.0]);
    let canvas = store.get(node()).unwrap();
    assert_eq!(pixel(canvas, 63, 32), [255, 0, 0, 255]);
    assert_eq!(pixel(canvas, 0, 0), [255, 0, 0, 255]);
}

#[test]
fn a_picture_drawn_small_is_averaged() {
    // One white column in eight: sampling would find it or miss it.
    let stripes = picture(256, 256, |x, _| if x % 8 == 0 { 0xffffff } else { 0 });
    let mut store = store(16, 16);
    let whole = [0.0, 0.0, 256.0, 256.0];
    store.draw_image(node(), &stripes, whole, [0.0, 0.0, 16.0, 16.0]);
    let [r, ..] = pixel(store.get(node()).unwrap(), 8, 8);
    assert!((30..=34).contains(&r), "{r}");
}

#[test]
fn a_source_rectangle_past_the_picture_draws_the_part_it_has() {
    let red = picture(10, 10, |_, _| 0xff0000);
    let mut store = store(40, 40);
    store.draw_image(
        node(),
        &red,
        [-10.0, 0.0, 20.0, 10.0],
        [0.0, 0.0, 40.0, 20.0],
    );
    let canvas = store.get(node()).unwrap();
    assert_eq!(pixel(canvas, 19, 5), [0; 4]);
    assert_eq!(pixel(canvas, 20, 5), [255, 0, 0, 255]);
    assert_eq!(pixel(canvas, 39, 19), [255, 0, 0, 255]);
    assert_eq!(pixel(canvas, 30, 21), [0; 4]);
}

#[test]
fn patterns_repeat_along_the_axes_they_name() {
    let red = picture(4, 4, |_, _| 0xff0000);
    for (repeat, across, down) in [
        ((true, true), true, true),
        ((true, false), true, false),
        ((false, true), false, true),
        ((false, false), false, false),
    ] {
        let mut store = store(20, 20);
        let pattern = Rc::new(store.pattern(&red, repeat).unwrap());
        let canvas = store.surface(node()).unwrap();
        canvas.set_paint(PaintSlot::Fill, Paint::Pattern(pattern.clone()));
        canvas.state.matrix = Matrix([1.0, 0.0, 0.0, 1.0, 2.0, 2.0]);
        canvas.fill_rect(-2.0, -2.0, 20.0, 20.0);
        let red_at = |canvas: &Canvas2d, x, y| pixel(canvas, x, y) == [255, 0, 0, 255];
        assert!(red_at(canvas, 3, 3), "{repeat:?}");
        assert_eq!(red_at(canvas, 15, 3), across, "{repeat:?}");
        assert_eq!(red_at(canvas, 3, 15), down, "{repeat:?}");
        assert_eq!(red_at(canvas, 15, 15), across && down, "{repeat:?}");
        // `setTransform` moves it under the shape.
        canvas.clear_rect(-2.0, -2.0, 20.0, 20.0);
        pattern.matrix.set(Matrix([1.0, 0.0, 0.0, 1.0, 10.0, 10.0]));
        canvas.fill_rect(-2.0, -2.0, 20.0, 20.0);
        assert!(red_at(canvas, 13, 13), "{repeat:?}");
        assert_eq!(red_at(canvas, 3, 3), across && down, "{repeat:?}");
    }
}

#[test]
fn patterns_hold_so_many_pixels_and_let_them_go() {
    let side = (MAX_PATTERN_PIXELS / 4).isqrt() as u32;
    let mut store = store(side, side);
    let take = |store: &mut CanvasStore| {
        // A new bitmap each time: the pattern still has the last one.
        store.surface(node()).unwrap().fill_rect(0.0, 0.0, 1.0, 1.0);
        let source = store.source(node()).unwrap();
        store.pattern(&source, (true, true))
    };
    let mut kept: Vec<Pattern> = (0..4).map(|_| take(&mut store).unwrap()).collect();
    assert!(!store.take_first_refusal());
    assert!(take(&mut store).is_none());
    assert!(store.take_first_refusal());
    // One more of a bitmap that is held costs nothing.
    let source = store.source(node()).unwrap();
    kept.pop();
    let first = store.pattern(&source, (true, true)).unwrap();
    let again = store.pattern(&source, (false, true)).unwrap();
    drop(first);
    assert!(take(&mut store).is_none());
    drop(again);
    drop(source);
    assert!(take(&mut store).is_some());
}

#[test]
fn an_opaque_canvas_is_black_where_nothing_is_drawn() {
    let mut store = CanvasStore::default();
    store.open(node(), (4, 4), true);
    assert_eq!(pixel(store.get(node()).unwrap(), 0, 0), [0, 0, 0, 255]);
    let canvas = store.surface(node()).unwrap();
    canvas.set_paint(PaintSlot::Fill, Paint::Color(RED));
    canvas.fill_rect(0.0, 0.0, 4.0, 4.0);
    canvas.clear_rect(0.0, 0.0, 2.0, 4.0);
    assert_eq!(pixel(canvas, 0, 0), [0, 0, 0, 255]);
    assert_eq!(pixel(canvas, 3, 0), [255, 0, 0, 255]);
    // Nor does compositing that takes alpha away leave it clear.
    for op in ["destination-out", "xor", "source-in", "clear", "copy"] {
        canvas.state.op = CompositeOp::parse(op).unwrap();
        canvas.state.alpha = 0.5;
        canvas.fill_rect(0.0, 0.0, 4.0, 2.0);
        assert_eq!(pixel(canvas, 0, 0)[3], 255, "{op}");
        assert_eq!(pixel(canvas, 3, 3)[3], 255, "{op}");
    }
}

#[test]
fn pixels_are_read_from_as_far_off_as_a_page_can_ask() {
    let mut store = store(4, 4);
    let canvas = store.surface(node()).unwrap();
    canvas.fill_rect(0.0, 0.0, 4.0, 4.0);
    for far in [i64::MIN, i64::MIN + 1, i64::MAX] {
        assert_eq!(pixel(canvas, far, far), [0; 4]);
    }
}

#[test]
fn clips_nest_and_restore_undoes_them() {
    let mut store = store(20, 20);
    let canvas = store.surface(node()).unwrap();
    let rect = |x: f64, y: f64, w: f64, h: f64| {
        let mut path = CanvasPath::default();
        path.rect(&Matrix::IDENTITY, (x, y), (w, h));
        path
    };
    canvas.save();
    canvas.clip(&rect(0.0, 0.0, 10.0, 20.0), false);
    canvas.clip(&rect(0.0, 0.0, 20.0, 10.0), false);
    canvas.fill_rect(0.0, 0.0, 20.0, 20.0);
    assert_eq!(pixel(canvas, 9, 9)[3], 255);
    assert_eq!(pixel(canvas, 10, 9)[3], 0);
    assert_eq!(pixel(canvas, 9, 10)[3], 0);
    // `copy` replaces what is inside the clip only.
    canvas.state.op = CompositeOp::parse("copy").unwrap();
    canvas.set_paint(PaintSlot::Fill, Paint::Color(RED));
    canvas.fill_rect(0.0, 0.0, 5.0, 5.0);
    assert_eq!(pixel(canvas, 4, 4), [255, 0, 0, 255]);
    assert_eq!(pixel(canvas, 9, 9), [0; 4]);
    canvas.restore();
    canvas.fill_rect(12.0, 12.0, 4.0, 4.0);
    assert_eq!(pixel(canvas, 13, 13), [0, 0, 0, 255]);
}

#[test]
fn gradients_take_stops_in_offset_order() {
    let mut store = store(100, 10);
    let canvas = store.surface(node()).unwrap();
    let gradient = Rc::new(RefCell::new(Gradient::new(GradientShape::Linear {
        from: (0.0, 0.0),
        to: (100.0, 0.0),
    })));
    canvas.set_paint(PaintSlot::Fill, Paint::Gradient(gradient.clone()));
    canvas.fill_rect(0.0, 0.0, 100.0, 5.0);
    assert_eq!(pixel(canvas, 50, 1), [0; 4], "no stops paint nothing");
    // Added after the style was set: they count.
    gradient.borrow_mut().add_stop(1.0, BLUE);
    gradient.borrow_mut().add_stop(0.0, RED);
    canvas.fill_rect(0.0, 0.0, 100.0, 5.0);
    let [r, _, b, a] = pixel(canvas, 50, 1);
    assert!((120..136).contains(&r) && (120..136).contains(&b) && a == 255);
    assert!(pixel(canvas, 1, 1)[0] > 245);
    assert!(pixel(canvas, 98, 1)[2] > 245);
}

#[test]
fn colours_read_back_as_html_serializes_them() {
    let back = |text: &str| parse_color(text).map(serialize_color);
    assert_eq!(back("red").as_deref(), Some("#ff0000"));
    assert_eq!(back(" #ABC ").as_deref(), Some("#aabbcc"));
    assert_eq!(
        back("rgba(1, 2, 3, 0.5)").as_deref(),
        Some("rgba(1, 2, 3, 0.5)")
    );
    assert_eq!(back("transparent").as_deref(), Some("rgba(0, 0, 0, 0)"));
    for bad in [
        "",
        "reddish",
        "red; color: blue",
        "red !important",
        "inherit",
    ] {
        assert_eq!(back(bad), None, "{bad}");
    }
}

#[test]
fn points_are_found_in_paths_and_strokes() {
    let mut path = CanvasPath::default();
    let m = Matrix::IDENTITY;
    path.rect(&m, (0.0, 0.0), (20.0, 20.0));
    path.rect(&m, (5.0, 5.0), (10.0, 10.0));
    assert!(path.contains((10.0, 10.0), false));
    assert!(!path.contains((10.0, 10.0), true));
    assert!(path.contains((20.0, 20.0), false), "the outline is inside");
    assert!(!path.contains((20.1, 10.0), false));
    let mut circle = CanvasPath::default();
    circle.arc(
        &m,
        EllipseArc {
            center: (0.0, 0.0),
            radii: (10.0, 10.0),
            rotation: 0.0,
            from: 0.0,
            to: 7.0,
            counterclockwise: false,
        },
    );
    assert!(circle.contains((0.0, 9.9), false));
    assert!(!circle.contains((0.0, 10.1), false));
    let mut canvas = Canvas2d::new(10, 10);
    canvas.state.line.width = 4.0;
    assert!(canvas.stroke_contains(&circle, (0.0, 11.5)));
    assert!(!canvas.stroke_contains(&circle, (0.0, 5.0)));
}

#[test]
fn svg_path_strings_draw_up_to_their_first_error() {
    let path = CanvasPath::from_svg("M0 0h10v10h-10z m20 0 l5 5 oops l100 100");
    assert!(path.contains((5.0, 5.0), false));
    assert!(!path.contains((60.0, 60.0), false));
    assert!(CanvasPath::from_svg("nonsense").is_empty());
}

fn shadow(color: Color, blur: f64, offset: (f64, f64)) -> Shadow {
    Shadow {
        color,
        blur,
        offset,
    }
}

#[test]
fn a_shadow_falls_under_its_shape_and_from_outside_the_canvas() {
    let mut store = store(40, 20);
    let canvas = store.surface(node()).unwrap();
    canvas.set_paint(PaintSlot::Fill, Paint::Color(RED));
    let half = Color { a: 128, ..BLUE };
    // The transform moves the shape, not the offset.
    canvas.state.matrix = Matrix([2.0, 0.0, 0.0, 2.0, 0.0, 0.0]);
    canvas.state.shadow = shadow(half, 0.0, (4.0, 0.0));
    canvas.fill_rect(1.0, 1.0, 5.0, 5.0);
    assert_eq!(pixel(canvas, 11, 5), [255, 0, 0, 255]);
    assert_eq!(pixel(canvas, 15, 5), [0, 0, 255, 128]);
    assert_eq!(pixel(canvas, 16, 5), [0; 4]);

    // As faint as the shape is.
    canvas.state.shadow = shadow(BLUE, 0.0, (1000.0, 0.0));
    canvas.state.alpha = 0.5;
    canvas.fill_rect(-490.0, 1.0, 5.0, 5.0);
    assert_eq!(pixel(canvas, 25, 5), [0, 0, 255, 128]);
}

#[test]
fn a_shape_off_the_canvas_casts_the_shadow_it_would_on_it() {
    // Each drawn `far` to the left, its shadow moved back.
    let shot = |far: f64, draw: &dyn Fn(&mut CanvasStore)| {
        let mut store = store(100, 60);
        let canvas = store.surface(node()).unwrap();
        canvas.state.matrix = Matrix([1.0, 0.0, 0.0, 1.0, -far, 0.0]);
        canvas.state.shadow = shadow(BLUE, 0.0, (far, 0.0));
        draw(&mut store);
        store.get(node()).unwrap().read_pixels(0, 0, 100, 60)
    };
    let tile = picture(50, 50, |_, _| 0xff_00_00);
    for repeat in [(false, false), (true, false), (false, true), (true, true)] {
        let pixels = shot(200.0, &|store| {
            let pattern = store.pattern(&tile, repeat).unwrap();
            let canvas = store.surface(node()).unwrap();
            canvas.set_paint(PaintSlot::Fill, Paint::Pattern(Rc::new(pattern)));
            canvas.fill_rect(-200.0, -60.0, 400.0, 120.0);
        });
        let at = |x: usize, y: usize| pixels[(y * 100 + x) * 4 + 3];
        let seen = [at(25, 25), at(75, 25), at(25, 55)].map(|a| a == 255);
        assert_eq!(seen, [true, repeat.0, repeat.1], "{repeat:?}");
    }

    let ring = |store: &mut CanvasStore| {
        let canvas = store.surface(node()).unwrap();
        canvas.state.line.width = 4.0;
        let mut path = CanvasPath::default();
        let radii = [(20.0, 20.0); 4];
        let m = canvas.state.matrix;
        path.round_rect(&m, (10.0, 10.0), (80.0, 40.0), radii);
        canvas.stroke(&path);
    };
    let (near, far) = (shot(1000.0, &ring), shot(99_999.0, &ring));
    let off = near.iter().zip(&far).filter(|(a, b)| a.abs_diff(**b) > 64);
    assert_eq!(off.count(), 0);
}

#[test]
fn a_blurred_shadow_spreads_evenly_and_loses_nothing() {
    // The last is worked out on fewer pixels than it is drawn on.
    for blur in [2.0, 6.0, 12.0, 40.0] {
        let mut store = store(200, 200);
        let canvas = store.surface(node()).unwrap();
        canvas.state.shadow = shadow(BLUE, blur, (300.0, 0.0));
        canvas.fill_rect(-220.0, 80.0, 40.0, 40.0);
        let alpha = |x, y| i32::from(pixel(canvas, x, y)[3]);
        let mut sum = 0;
        for y in 0..200 {
            for x in 0..200 {
                sum += alpha(x, y);
                let mirrored = alpha(199 - x, y).abs_diff(alpha(x, y));
                assert!(mirrored <= 3, "blur {blur}: {mirrored} at {x},{y}");
                assert!(alpha(x, y).abs_diff(alpha(y, x)) <= 3);
            }
        }
        let whole = 40 * 40 * 255;
        assert!((sum - whole).abs() < whole / 50, "blur {blur}: {sum}");
        // Half way down at the shape's edge, if the blur is narrower than it.
        let edge = alpha(80, 100) + alpha(79, 100);
        assert!(blur > 20.0 || (edge - 255).abs() < 16, "{edge}");
    }
}

#[test]
fn a_font_reads_back_in_pixels() {
    let em = |value: &crate::css::Value| match value {
        crate::css::Value::Length(v, crate::css::Unit::Em) => v * 20.0,
        _ => 24.0,
    };
    let cases = [
        ("12px Arial, SANS-SERIF", "12px Arial, sans-serif"),
        ("bold 1.5em 'Open Sans'", "bold 30px \"Open Sans\""),
        ("small-caps italic 400 12px/2 A", "italic small-caps 12px A"),
        ("300 9pt 맑은고딕", "300 12px 맑은고딕"),
        ("larger serif", "24px serif"),
    ];
    for (text, shown) in cases {
        let font = Font::parse(text, em).map(|(_, shown)| shown);
        assert_eq!(font.as_deref(), Some(shown), "{text}");
    }
    let wrong = [
        "",
        "12px",
        "inherit",
        "12px inherit",
        "12px a; color: red",
        "12px a !important",
        "var(--f)",
        "-1px a",
    ];
    for text in wrong {
        assert_eq!(Font::parse(text, em), None, "{text}");
    }
}

// With no fonts installed a letter is 6×7 cells, a cell a pixel at 8px.
#[test]
fn text_is_measured_and_placed_as_its_attributes_say() {
    let mut store = store(100, 40);
    let set = |store: &mut CanvasStore, font: &str| {
        let font = Font::parse(font, |_| 0.0).unwrap().0;
        store.surface(node()).unwrap().state.text.font = Rc::new(font);
    };
    set(&mut store, "8px a");
    let m = store.measure_text(node(), "HI H", false).unwrap();
    assert_eq!(m.width, 22.0);
    assert_eq!((m.font, m.em), ([7.0, 1.0], [7.0, 1.0]));
    assert_eq!((m.ink[2], m.ink[3]), (7.0, 0.0));
    set(&mut store, "16px a");
    let plain = store.measure_text(node(), "HI H", false).unwrap();
    assert_eq!(plain.width, 44.0);

    let text = |store: &mut CanvasStore| {
        let canvas = store.surface(node()).unwrap();
        canvas.state.text.letter_spacing = Spacing { px: 1.0, em: 0.0 };
        canvas.state.text.word_spacing = Spacing { px: 0.0, em: 0.5 };
        canvas.state.text.set_align("end");
        canvas.state.text.set_baseline("top");
    };
    text(&mut store);
    let m = store.measure_text(node(), "HI\tH", false).unwrap();
    assert_eq!(m.width, 44.0 + 4.0 + 8.0);
    // It ends at the point it is drawn at, and its top is on it.
    assert_eq!(m.ink[0], m.width);
    assert_eq!((m.ink[2], m.baselines[1]), (0.0, -14.0));
    // Right to left it starts there: the mirror of `end`.
    let m = store.measure_text(node(), "HI H", true).unwrap();
    assert_eq!(m.ink[0], 0.0);

    store.draw_text(node(), PaintSlot::Fill, "HH", (60.0, 10.0), None, false);
    let canvas = store.surface(node()).unwrap();
    let drawn: Vec<(i64, i64)> = (0..4000)
        .map(|i| (i % 100, i / 100))
        .filter(|&(x, y)| pixel(canvas, x, y)[3] > 0)
        .collect();
    let bounds = |of: fn(&(i64, i64)) -> i64| {
        let all = drawn.iter().map(of);
        (all.clone().min().unwrap(), all.max().unwrap())
    };
    assert_eq!(bounds(|p| p.1), (10, 23));
    assert_eq!(bounds(|p| p.0).0, 60 - 26);

    // Squeezed into half its width; nowhere at all into none.
    canvas.clear_rect(0.0, 0.0, 100.0, 40.0);
    for (room, left) in [(Some(13.0), Some(47)), (Some(0.0), None)] {
        let at = (60.0, 10.0);
        store.draw_text(node(), PaintSlot::Fill, "HH", at, room, false);
        let canvas = store.surface(node()).unwrap();
        let found = (0..100).find(|&x| (0..40).any(|y| pixel(canvas, x, y)[3] > 0));
        assert_eq!(found, left);
        canvas.clear_rect(0.0, 0.0, 100.0, 40.0);
    }
}

/// Whatever numbers a page passes, a call ends without a panic.
#[test]
fn any_numbers_are_drawn_without_a_panic() {
    // xorshift: the same run every time.
    let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let cases = std::env::var("MB_FUZZ_CASES")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(400);
    const EXTREMES: [f64; 14] = [
        0.0, -0.0, 1.0, -1.0, 0.5, 1e-9, 1e-300, 32768.5, -65537.0, 1e7, -3e9, 1e38, -1e300, 1e308,
    ];
    let ops = [
        "source-over",
        "copy",
        "xor",
        "destination-in",
        "luminosity",
        "lighter",
    ];
    for _ in 0..cases {
        let mut n = || {
            let r = next();
            if r % 3 == 0 {
                EXTREMES[(r >> 8) as usize % EXTREMES.len()]
            } else {
                ((r >> 8) % 4000) as f64 / 20.0 - 60.0
            }
        };
        let mut store = store(60, 40);
        let canvas = store.surface(node()).unwrap();
        for _ in 0..12 {
            let pick = n().abs() as usize;
            let m = canvas.state.matrix;
            match pick % 12 {
                0 => canvas.state.matrix = m.then(Matrix([n(), n(), n(), n(), n(), n()])),
                1 => canvas.path.move_to(&m, (n(), n())),
                2 => canvas.path.line_to(&m, (n(), n())),
                3 => canvas.path.cubic_to(&m, (n(), n()), (n(), n()), (n(), n())),
                4 => canvas.path.arc_to(&m, (n(), n()), (n(), n()), n().abs()),
                5 => canvas.path.arc(
                    &m,
                    EllipseArc {
                        center: (n(), n()),
                        radii: (n().abs(), n().abs()),
                        rotation: n(),
                        from: n(),
                        to: n(),
                        counterclockwise: pick.is_multiple_of(2),
                    },
                ),
                6 => {
                    let r = [(); 4].map(|()| (n().abs(), n().abs()));
                    canvas.path.round_rect(&m, (n(), n()), (n(), n()), r);
                }
                7 => {
                    canvas.state.line.width = n().abs().max(1e-300);
                    canvas.state.line.miter_limit = n().abs().max(1e-300);
                    canvas
                        .state
                        .line
                        .set_cap(["butt", "round", "square"][pick % 3]);
                    canvas
                        .state
                        .line
                        .set_join(["miter", "round", "bevel"][pick % 3]);
                    canvas.state.line.dash = vec![n().abs(), n().abs()];
                    canvas.state.line.dash_offset = n();
                }
                8 => {
                    let shape = match pick % 3 {
                        0 => GradientShape::Linear {
                            from: (n(), n()),
                            to: (n(), n()),
                        },
                        1 => GradientShape::Radial {
                            from: (n(), n(), n().abs()),
                            to: (n(), n(), n().abs()),
                        },
                        _ => GradientShape::Conic {
                            angle: n(),
                            center: (n(), n()),
                        },
                    };
                    let mut gradient = Gradient::new(shape);
                    gradient.add_stop(0.2, RED);
                    gradient.add_stop(0.2, BLUE);
                    let paint = Paint::Gradient(Rc::new(RefCell::new(gradient)));
                    canvas.set_paint(PaintSlot::Fill, paint.clone());
                    canvas.set_paint(PaintSlot::Stroke, paint);
                }
                9 => canvas.fill_rect(n(), n(), n(), n()),
                10 => canvas.stroke_rect(n(), n(), n(), n()),
                11 if n() > 0.0 => {
                    canvas.state.shadow = Shadow {
                        color: BLUE,
                        blur: n().abs(),
                        offset: (n(), n()),
                    };
                }
                _ => canvas.state.op = CompositeOp::parse(ops[pick % ops.len()]).unwrap(),
            }
        }
        let path = canvas.path.clone();
        canvas.fill(&path, true);
        canvas.stroke(&path);
        canvas.clip(&path, false);
        canvas.clear_rect(n(), n(), n(), n());
        path.contains((n(), n()), false);
        canvas.stroke_contains(&path, (n(), n()));

        let whole = |n: f64| n as i32;
        let dirty = [(); 4].map(|()| whole(n()));
        canvas.put_pixels(&[127; 9 * 4 * 4], 9, (whole(n()), whole(n())), dirty);
        let smooth = n() > 0.0;
        canvas.state.smooth = smooth;
        let (from, to) = ([(); 4].map(|()| n()), [(); 4].map(|()| n()));
        let sprites = picture(23, 17, |x, y| (x * y) as u32);
        store.draw_image(node(), &sprites, from, to);
        let itself = store.source(node()).unwrap();
        store.draw_image(node(), &itself, from, to);
        let pattern = store.pattern(&itself, (n() > 0.0, n() > 0.0)).unwrap();
        pattern.matrix.set(Matrix([(); 6].map(|()| n())));
        let canvas = store.surface(node()).unwrap();
        canvas.set_paint(PaintSlot::Fill, Paint::Pattern(Rc::new(pattern)));
        canvas.fill(&path, true);
        let text = &mut canvas.state.text;
        text.set_align(["start", "center", "right"][whole(n()).unsigned_abs() as usize % 3]);
        text.letter_spacing = Spacing {
            px: n() as f32,
            em: n() as f32,
        };
        store.measure_text(node(), "a b", true);
        for slot in [PaintSlot::Fill, PaintSlot::Stroke] {
            let (at, room) = ((n(), n()), Some(n()));
            store.draw_text(node(), slot, "a b", at, room, false);
        }
    }
}
