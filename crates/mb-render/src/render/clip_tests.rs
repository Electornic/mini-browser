use crate::{css, html, layout, layout::Rect, render, style};

use super::{Color, CornerRadii, DisplayCommand, TextCommand, rasterize, walk_commands};

const RED: Color = Color {
    r: 255,
    g: 0,
    b: 0,
    a: 255,
};

fn display_list(html_source: &str, css_source: &str) -> Vec<DisplayCommand> {
    let document = html::parse(html_source).unwrap();
    let root = *document.roots().last().unwrap();
    let stylesheet = css::parse(css_source).unwrap();
    let styled = style::style_tree(&document, root, &[stylesheet]);
    let layout = layout::layout_tree_with_viewport(&styled, 400.0, Some(300.0));
    let images = std::collections::HashMap::new();
    render::build_display_list(&layout, &render::PaintContext::empty(&images))
}

fn texts(commands: &[DisplayCommand]) -> Vec<String> {
    let mut out = Vec::new();
    walk_commands(commands, &mut |c| {
        if let DisplayCommand::Text(t) = c {
            out.push(t.text.clone());
        }
    });
    out
}

fn red(buffer: &[u32], width: usize, x: usize, y: usize) -> bool {
    buffer[y * width + x] == 0x00FF_0000
}

#[test]
fn pua_glyph_without_font_paints_nothing() {
    // 4a: icon fonts put their glyphs in the private-use area. With no
    // font for one, the glyph is left blank (its advance stays) rather
    // than drawn as a placeholder box. Tests run on the bitmap font;
    // the shaped path drops a missing (`.notdef`) private-use glyph.
    let text = |s: &str| {
        DisplayCommand::Text(TextCommand {
            text: s.into(),
            x: 0.0,
            y: 0.0,
            color: RED,
            font_size: 8.0,
            wrap_width: None,
            font_family: None,
            font_weight: 400,
            line_height: None,
        })
    };
    let any_red = |b: &[u32]| (0..8).any(|y| (0..32).any(|x| red(b, 32, x, y)));
    assert!(any_red(&rasterize(&[text("H")], 32, 8)), "control");
    assert!(!any_red(&rasterize(&[text("\u{E900}\u{F0001}")], 32, 8)));
    assert!(crate::render::raster::text::skips_missing_glyph(
        0, '\u{E900}'
    ));
    assert!(
        !crate::render::raster::text::skips_missing_glyph(0, 'A'),
        "other tofu stays"
    );
    assert!(
        !crate::render::raster::text::skips_missing_glyph(7, '\u{E900}'),
        "a font has it"
    );
}

fn white(buffer: &[u32], width: usize, x: usize, y: usize) -> bool {
    buffer[y * width + x] == 0x00FF_FFFF
}

#[test]
fn overflow_hidden_clips_child_paint() {
    let commands = display_list(
        "<div id=c><div id=k></div></div>",
        "#c { width: 10px; height: 10px; overflow: hidden; } #k { width: 20px; height: 20px; background: red; }",
    );
    let buffer = rasterize(&commands, 24, 24);
    assert!(red(&buffer, 24, 5, 5), "inside the clip");
    assert!(white(&buffer, 24, 15, 15), "outside the clip");
    assert!(white(&buffer, 24, 15, 5) && white(&buffer, 24, 5, 15));
}

#[test]
fn sr_only_text_paints_nothing() {
    let commands = display_list(
        "<div><a class=sr href='#m'>Skip to content</a><p>Visible</p></div>",
        ".sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); }",
    );
    assert_eq!(texts(&commands), ["Visible"]);
}

#[test]
fn positioned_z_layer_keeps_its_clip() {
    // The absolute child is painted in its own z-layer, outside the
    // overflow box's run of commands — it still finds its clip.
    let commands = display_list(
        "<div id=c><span id=a>Lifted</span></div>",
        "#c { position: relative; width: 10px; height: 10px; overflow: hidden; } #a { position: absolute; z-index: 5; left: 20px; width: 20px; height: 20px; background: red; }",
    );
    let buffer = rasterize(&commands, 48, 48);
    assert!(
        (0..48).all(|y| (0..48).all(|x| !red(&buffer, 48, x, y))),
        "the lifted box sits wholly outside the 10px clip"
    );
}

#[test]
fn consecutive_boxes_share_one_clip_group() {
    let commands = display_list(
        "<div id=c><p>one</p><p>two</p><p>three</p></div>",
        "#c { width: 100px; height: 30px; overflow: hidden; }",
    );
    let groups: Vec<usize> = commands
        .iter()
        .filter_map(|c| match c {
            DisplayCommand::ClipGroup(_, inner) => Some(inner.len()),
            _ => None,
        })
        .collect();
    assert_eq!(groups.len(), 1, "{commands:?}");
    assert_eq!(texts(&commands), ["one", "two", "three"]);
}

#[test]
fn body_overflow_hidden_does_not_clip_page() {
    let commands = display_list(
        "<html><head></head><body><p style='margin-top:1000px'>far below</p></body></html>",
        "html, body { height: 100%; overflow: hidden; }",
    );
    assert_eq!(texts(&commands), ["far below"]);
    assert!(
        !commands
            .iter()
            .any(|c| matches!(c, DisplayCommand::ClipGroup(..))),
        "nothing is clipped"
    );
}

#[test]
fn absolute_box_resets_flow_clip_for_its_text() {
    // Background and text of a dropdown that escapes a static overflow
    // box are both painted, unclipped.
    let commands = display_list(
        "<div style='position:relative'><div id=c><div id=d>menu item</div></div></div>",
        "#c { width: 100px; height: 10px; overflow: hidden; } #d { position: absolute; top: 40px; background: red; }",
    );
    assert_eq!(texts(&commands), ["menu item"]);
    assert!(
        !commands
            .iter()
            .any(|c| matches!(c, DisplayCommand::ClipGroup(..)))
    );
}

fn clipped(clip: Rect, inner: DisplayCommand) -> DisplayCommand {
    DisplayCommand::ClipGroup(clip, vec![inner])
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

#[test]
fn partially_clipped_text_is_scissored() {
    // Glyphs are blitted by byte loops that bypass tiny-skia's masks;
    // the scissor still stops them at the clip edge. (Tests run with
    // the 7x7 bitmap font: no shared FontSystem.)
    let text = DisplayCommand::Text(TextCommand {
        text: "HHHH".into(),
        x: 0.0,
        y: 0.0,
        color: RED,
        font_size: 8.0,
        wrap_width: None,
        font_family: None,
        font_weight: 400,
        line_height: None,
    });
    let full = rasterize(std::slice::from_ref(&text), 32, 8);
    let cut = rasterize(&[clipped(rect(0.0, 0.0, 6.0, 8.0), text)], 32, 8);
    let any_red =
        |b: &[u32], x0: usize, x1: usize| (0..8).any(|y| (x0..x1).any(|x| red(b, 32, x, y)));
    assert!(any_red(&full, 6, 32), "the run is wider than the clip");
    assert!(any_red(&cut, 0, 6), "the first glyph shows");
    assert!(!any_red(&cut, 6, 32), "nothing past the clip edge");
}

#[test]
fn clipped_rounded_rect_and_shadow_stop_at_the_clip() {
    let clip = rect(0.0, 0.0, 4.0, 8.0);
    for command in [
        DisplayCommand::RoundedRect(
            RED,
            rect(0.0, 0.0, 8.0, 8.0),
            CornerRadii {
                tl: 1.0,
                tr: 1.0,
                br: 1.0,
                bl: 1.0,
            },
        ),
        DisplayCommand::BoxShadow(super::ShadowCommand {
            rect: rect(0.0, 0.0, 8.0, 8.0),
            blur_radius: 0.0,
            color: RED,
            hole: None,
        }),
    ] {
        let buffer = rasterize(&[clipped(clip, command.clone())], 8, 8);
        assert!(red(&buffer, 8, 2, 4), "{command:?} inside");
        assert!(white(&buffer, 8, 5, 4), "{command:?} outside");
    }
}

#[test]
fn nested_clip_groups_intersect_and_empty_ones_paint_nothing() {
    let fill = DisplayCommand::SolidRect(RED, rect(0.0, 0.0, 8.0, 8.0));
    let nested = clipped(
        rect(0.0, 0.0, 6.0, 8.0),
        clipped(rect(2.0, 0.0, 6.0, 8.0), fill.clone()),
    );
    let buffer = rasterize(&[nested], 8, 8);
    assert!(white(&buffer, 8, 1, 4) && red(&buffer, 8, 3, 4) && white(&buffer, 8, 7, 4));
    let disjoint = clipped(
        rect(0.0, 0.0, 2.0, 8.0),
        clipped(rect(4.0, 0.0, 2.0, 8.0), fill),
    );
    let buffer = rasterize(&[disjoint], 8, 8);
    assert!(buffer.iter().all(|&p| p == 0x00FF_FFFF));
}

#[test]
fn scale_and_translate_move_the_clip_with_the_content() {
    let list = vec![clipped(
        rect(1.0, 2.0, 3.0, 4.0),
        DisplayCommand::SolidRect(RED, rect(0.0, 0.0, 10.0, 10.0)),
    )];
    match super::scale_display_list(&list, 2.0).as_slice() {
        [DisplayCommand::ClipGroup(clip, _)] => assert_eq!(*clip, rect(2.0, 4.0, 6.0, 8.0)),
        other => panic!("{other:?}"),
    }
    match super::translate(list, 5.0, 7.0).as_slice() {
        [DisplayCommand::ClipGroup(clip, inner)] => {
            assert_eq!(*clip, rect(6.0, 9.0, 3.0, 4.0));
            assert_eq!(
                inner[0],
                DisplayCommand::SolidRect(RED, rect(5.0, 7.0, 10.0, 10.0))
            );
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn walk_commands_descends_into_groups() {
    let text = |s: &str| {
        DisplayCommand::Text(TextCommand {
            text: s.into(),
            x: 0.0,
            y: 0.0,
            color: RED,
            font_size: 8.0,
            wrap_width: None,
            font_family: None,
            font_weight: 400,
            line_height: None,
        })
    };
    let list = vec![
        text("a"),
        clipped(rect(0.0, 0.0, 1.0, 1.0), text("b")),
        DisplayCommand::TransformGroup(super::Affine::rotate(0.5), vec![text("c")]),
    ];
    assert_eq!(texts(&list), ["a", "b", "c"]);
}
