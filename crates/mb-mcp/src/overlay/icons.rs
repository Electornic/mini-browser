use super::*;

// ---------------------------------------------------------------- icons ---
//
// The renderer has no paths, so icons are stamped: small squares along the
// strokes of the design's 14 px SVG icons.

pub(super) fn stroke(
    points: &[(f32, f32)],
    x: f32,
    y: f32,
    width: f32,
    color: Color,
) -> Vec<DisplayCommand> {
    let mut commands = Vec::new();
    for pair in points.windows(2) {
        let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
        let steps = ((x1 - x0).hypot(y1 - y0) * 2.0).ceil().max(1.0) as usize;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            commands.push(DisplayCommand::SolidRect(
                color,
                Rect {
                    x: x + x0 + (x1 - x0) * t - width / 2.0,
                    y: y + y0 + (y1 - y0) * t - width / 2.0,
                    width,
                    height: width,
                },
            ));
        }
    }
    commands
}

/// Green check (done), 14 × 14 at (x, y).
pub(super) fn check_icon(x: f32, y: f32, color: Color) -> Vec<DisplayCommand> {
    stroke(&[(2.5, 7.5), (5.5, 10.5), (11.5, 3.5)], x, y, 2.0, color)
}

/// Red cross (refused / failed), 14 × 14.
pub(super) fn cross_icon(x: f32, y: f32, color: Color) -> Vec<DisplayCommand> {
    let mut commands = stroke(&[(3.0, 3.0), (11.0, 11.0)], x, y, 2.0, color);
    commands.extend(stroke(&[(11.0, 3.0), (3.0, 11.0)], x, y, 2.0, color));
    commands
}

/// A ring (`fill` = None) or a dot of `diameter`, centred in a `box` square.
pub(super) fn ring_icon(
    x: f32,
    y: f32,
    size: f32,
    diameter: f32,
    color: Color,
    inside: Option<Color>,
) -> Vec<DisplayCommand> {
    let r = Rect {
        x: x + (size - diameter) / 2.0,
        y: y + (size - diameter) / 2.0,
        width: diameter,
        height: diameter,
    };
    let mut commands = vec![rounded(color, r, diameter / 2.0)];
    if let Some(inside) = inside {
        commands.push(rounded(
            inside,
            Rect {
                x: r.x + 2.0,
                y: r.y + 2.0,
                width: diameter - 4.0,
                height: diameter - 4.0,
            },
            diameter / 2.0 - 2.0,
        ));
    }
    commands
}

pub(super) fn pause_icon(x: f32, y: f32, size: f32, color: Color) -> [DisplayCommand; 2] {
    let bar = |dx: f32| {
        rounded(
            color,
            Rect {
                x: x + dx,
                y,
                width: size * 0.3,
                height: size,
            },
            1.0,
        )
    };
    [bar(size * 0.05), bar(size * 0.6)]
}

// An eye (board 2b "What the agent sees"), 16 × 16.
pub(super) fn eye_icon(x: f32, y: f32, color: Color) -> Vec<DisplayCommand> {
    let mut commands = stroke(
        &[
            (1.5, 8.0),
            (4.0, 5.0),
            (8.0, 3.5),
            (12.0, 5.0),
            (14.5, 8.0),
            (12.0, 11.0),
            (8.0, 12.5),
            (4.0, 11.0),
            (1.5, 8.0),
        ],
        x,
        y,
        1.5,
        color,
    );
    commands.extend(ring_icon(x + 5.0, y + 5.0, 6.0, 5.0, color, None));
    commands
}

// A globe (board 2b "Allowed sites"), 16 × 16: a ring, the equator and
// a meridian.
pub(super) fn globe_icon(x: f32, y: f32, color: Color) -> Vec<DisplayCommand> {
    let mut commands = ring_icon(x, y, 16.0, 14.0, color, Some(p::page()));
    commands.extend(stroke(&[(2.0, 8.0), (14.0, 8.0)], x, y, 1.5, color));
    commands.extend(stroke(
        &[(8.0, 1.5), (5.5, 5.0), (5.5, 11.0), (8.0, 14.5)],
        x,
        y,
        1.5,
        color,
    ));
    commands.extend(stroke(
        &[(8.0, 1.5), (10.5, 5.0), (10.5, 11.0), (8.0, 14.5)],
        x,
        y,
        1.5,
        color,
    ));
    commands
}

// A right-pointing triangle, one 1px strip per row.
pub(super) fn play_icon(x: f32, y: f32, size: f32, color: Color) -> Vec<DisplayCommand> {
    let rows = size.round() as usize;
    (0..rows)
        .map(|i| {
            let t = (i as f32 + 0.5) / size;
            let width = (1.0 - (2.0 * t - 1.0).abs()) * size * 0.85;
            DisplayCommand::SolidRect(
                color,
                Rect {
                    x: x + size * 0.1,
                    y: y + i as f32,
                    width,
                    height: 1.0,
                },
            )
        })
        .collect()
}

// The 32 px soft-orange circle at the head of a card that needs the person,
// holding "!" (approval) or a padlock (password handoff).
pub(super) fn card_badge(x: f32, y: f32, lock: bool) -> Vec<DisplayCommand> {
    let mut commands = vec![rounded(
        p::person_soft(),
        Rect {
            x,
            y,
            width: 32.0,
            height: 32.0,
        },
        16.0,
    )];
    let (cx, cy) = (x + 16.0, y + 16.0);
    if lock {
        commands.extend(framed_rect(
            Rect {
                x: cx - 5.0,
                y: cy - 1.0,
                width: 10.0,
                height: 7.0,
            },
            1.5,
            p::ink(),
            p::person_soft(),
        ));
        commands.extend(stroke(
            &[
                (-2.5, -1.0),
                (-2.5, -3.5),
                (-1.5, -5.0),
                (1.5, -5.0),
                (2.5, -3.5),
                (2.5, -1.0),
            ],
            cx,
            cy,
            1.6,
            p::ink(),
        ));
    } else {
        commands.push(rounded(
            p::ink(),
            Rect {
                x: cx - 1.0,
                y: cy - 6.0,
                width: 2.0,
                height: 8.0,
            },
            1.0,
        ));
        commands.push(rounded(
            p::ink(),
            Rect {
                x: cx - 1.0,
                y: cy + 4.0,
                width: 2.0,
                height: 2.0,
            },
            1.0,
        ));
    }
    commands
}
