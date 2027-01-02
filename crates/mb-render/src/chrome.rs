// Pure painting helpers and hit-region rects for the browser chrome (tab strip,
// toolbar, address bar, nav buttons). Kept module-local so `BrowserState` only
// needs `ChromeState` + `chrome_commands` + the per-button rects, with no
// awareness of pixel-level layout.

use crate::{css, layout, palette, render, resource::LoadedImage, tab_strip};

// These constants define the browser chrome at the top of the window
// (design board "2 · Browser chrome"). Everything below `CHROME_HEIGHT` is
// treated as page content. The chrome stacks a tab strip on top of a white
// toolbar; toolbar constants are expressed in screen coordinates so they
// already include `TAB_STRIP_HEIGHT` as their top offset.
//
// `CHROME_HEIGHT` is shared with the agent (click coordinates, screenshot
// cropping, window size = viewport + chrome), so the design's optional rows
// (the blue "agent is driving" bar, the bottom status bar) are not chrome
// rows here: the status text sits at the right end of the tab strip, and
// agent windows put their pill in the accessory slot (`ChromeExtras`).
pub const TAB_STRIP_HEIGHT: f32 = 44.0;
pub const TOOLBAR_HEIGHT: f32 = 52.0;
pub const CHROME_HEIGHT: f32 = TAB_STRIP_HEIGHT + TOOLBAR_HEIGHT;
pub const NAV_BUTTON_WIDTH: f32 = 36.0;
pub const NAV_BUTTON_HEIGHT: f32 = 36.0;
pub const NAV_BUTTON_Y: f32 = TAB_STRIP_HEIGHT + (TOOLBAR_HEIGHT - NAV_BUTTON_HEIGHT) / 2.0;
const TOOLBAR_GAP: f32 = 6.0;
const BUTTON_RADIUS: f32 = 8.0;
pub const BACK_BUTTON_X: f32 = 12.0;
pub const FORWARD_BUTTON_X: f32 = BACK_BUTTON_X + NAV_BUTTON_WIDTH + TOOLBAR_GAP;
pub const REFRESH_BUTTON_X: f32 = FORWARD_BUTTON_X + NAV_BUTTON_WIDTH + TOOLBAR_GAP;
pub const ADDRESS_BOX_X: f32 = REFRESH_BUTTON_X + NAV_BUTTON_WIDTH + TOOLBAR_GAP;
pub const ADDRESS_BOX_Y: f32 = NAV_BUTTON_Y;
pub const ADDRESS_BOX_HEIGHT: f32 = 36.0;
const ADDRESS_RADIUS: f32 = 10.0;
pub const ADDRESS_TEXT_X: f32 = ADDRESS_BOX_X + 12.0;
/// Between the end of the address's text and the field's edge.
const ADDRESS_TEXT_PAD: f32 = 12.0;
pub const ADDRESS_FONT_SIZE: f32 = 14.0;
pub const ADDRESS_TEXT_Y: f32 =
    ADDRESS_BOX_Y + (ADDRESS_BOX_HEIGHT - ADDRESS_FONT_SIZE * 1.2) / 2.0;
// When the current URL is https, the address bar paints a small padlock
// at its left edge and shifts the text right so glyphs do not overlap
// the icon. The HTTPS_ADDRESS_TEXT_X offset is calibrated to leave ~5px
// breathing room past the lock's rightmost stamp (`lock_icon_commands`).
pub const HTTPS_ADDRESS_TEXT_X: f32 = ADDRESS_BOX_X + 28.0;
// The scheme chip ("http") of a non-https page, shown while the bar is not
// being edited (design board 2): mono 11 px on white with a 1 px border.
const SCHEME_CHIP_FONT: f32 = 11.0;
const SCHEME_CHIP_HEIGHT: f32 = 20.0;
const SCHEME_CHIP_PAD: f32 = 6.0;
pub const STATUS_FONT_SIZE: f32 = 12.0;
pub const MENU_BUTTON_WIDTH: f32 = 36.0;
pub const MENU_BUTTON_RIGHT_PAD: f32 = 12.0;
pub const MENU_BUTTON_GAP: f32 = TOOLBAR_GAP;
pub const TAB_X: f32 = 12.0;
pub const TAB_Y: f32 = TAB_STRIP_HEIGHT - TAB_HEIGHT;
pub const TAB_WIDTH: f32 = 240.0;
pub const TAB_HEIGHT: f32 = 34.0;
pub const TAB_RADIUS: f32 = 10.0;
pub const TAB_TITLE_X: f32 = TAB_X + 12.0;
pub const TAB_TITLE_FONT_SIZE: f32 = 13.0;
pub const TAB_TITLE_Y: f32 = TAB_Y + (TAB_HEIGHT - TAB_TITLE_FONT_SIZE * 1.2) / 2.0;
// Favicon sits to the left of the tab title at 16×16, centred on the tab.
pub const TAB_FAVICON_X: f32 = TAB_X + 12.0;
pub const TAB_FAVICON_Y: f32 = TAB_Y + (TAB_HEIGHT - TAB_FAVICON_SIZE) / 2.0;
pub const TAB_FAVICON_SIZE: f32 = 16.0;
// When a favicon is present, the title shifts right by the icon
// width plus an 8px gap. Tabs without a favicon keep `TAB_TITLE_X`,
// so plain pages do not pay icon-sized left pad they cannot use.
pub const TAB_TITLE_X_WITH_FAVICON: f32 = TAB_FAVICON_X + TAB_FAVICON_SIZE + 8.0;

/// What an embedder adds to the plain chrome. `mb-shell` uses the default
/// (a plain browser, design board 6); `mb-mcp --window` reserves a slot for
/// its agent pill (boards 2 / 3).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ChromeExtras {
    /// Width reserved between the address bar and ⋮ for a pill the
    /// embedder paints into `accessory_rect` (0 = no slot).
    pub accessory_width: f32,
    /// ⋮ drawn pressed: its menu is open.
    pub menu_open: bool,
    /// Width reserved at the right of the tab strip for something the
    /// embedder paints into `strip_slot_rect` (0 = none). The tab shrinks
    /// to make room and the status text isn't drawn. The narrow
    /// observation window puts its agent bar there: inside the chrome, so
    /// `CHROME_HEIGHT` and the page below never move.
    pub strip_reserved: f32,
}

/// The narrowest the tab gets when the strip is shared.
pub const MIN_TAB_WIDTH: f32 = 96.0;
/// Height of the strip slot (`strip_slot_rect`).
pub const STRIP_SLOT_HEIGHT: f32 = 32.0;

/// Where an embedder's strip content goes (see `ChromeExtras::strip_reserved`).
pub fn strip_slot_rect(viewport_width: f32, reserved: f32) -> layout::Rect {
    layout::Rect {
        x: viewport_width - 12.0 - reserved,
        y: (TAB_STRIP_HEIGHT - STRIP_SLOT_HEIGHT) / 2.0,
        width: reserved,
        height: STRIP_SLOT_HEIGHT,
    }
}

/// The tab's width: full, or what's left beside a reserved strip slot.
pub fn tab_width(viewport_width: f32, reserved: f32) -> f32 {
    if reserved <= 0.0 {
        return TAB_WIDTH;
    }
    let slot = strip_slot_rect(viewport_width, reserved);
    (slot.x - 8.0 - TAB_X).clamp(MIN_TAB_WIDTH, TAB_WIDTH)
}

#[derive(Debug, Clone, Copy)]
pub struct ChromeState<'a> {
    pub viewport_width: usize,
    pub address_input: &'a str,
    pub status_text: &'a str,
    /// Resolved when painted, so it follows a theme switch.
    pub status_color: palette::Tone,
    pub address_bar_focused: bool,
    pub address_bar_selected: bool,
    pub show_caret: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub hovered_action: Option<ChromeAction>,
    pub tab_title: &'a str,
    /// True when the current page was loaded over `https`. Drives the
    /// padlock icon at the left of the address bar; `false` (http /
    /// about:blank / file://) leaves that area to the scheme chip.
    pub is_https: bool,
    /// Favicon to render to the left of the tab title, if the document
    /// exposed `<link rel="icon">` and the fetch + decode succeeded.
    /// `None` keeps the title at its unshifted origin so plain pages
    /// do not paint a 16-px gap of nothing.
    pub tab_favicon: Option<&'a LoadedImage>,
    /// The window's tabs. `None`: one tab, drawn from `tab_title`,
    /// `tab_favicon` and `extras`.
    pub strip: Option<&'a tab_strip::TabStrip>,
    pub extras: ChromeExtras,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChromeAction {
    Back,
    Forward,
    Refresh,
    Menu,
}

pub(crate) fn label(
    text: impl Into<String>,
    x: f32,
    y: f32,
    size: f32,
    color: css::Color,
    mono: bool,
    weight: u16,
) -> render::DisplayCommand {
    render::DisplayCommand::Text(render::TextCommand {
        text: text.into(),
        x,
        y,
        color,
        font_size: size,
        wrap_width: None,
        font_family: mono.then(|| palette::MONO.to_string()),
        font_weight: weight,
        line_height: None,
    })
}

// A rounded box with a 1 px border (the renderer only fills, so the border
// is the outer fill and the inside is painted over it).
pub fn framed_rect(
    rect: layout::Rect,
    radius: f32,
    border: css::Color,
    fill: css::Color,
) -> [render::DisplayCommand; 2] {
    [
        render::DisplayCommand::RoundedRect(border, rect, render::CornerRadii::uniform(radius)),
        render::DisplayCommand::RoundedRect(
            fill,
            layout::Rect {
                x: rect.x + 1.0,
                y: rect.y + 1.0,
                width: (rect.width - 2.0).max(0.0),
                height: (rect.height - 2.0).max(0.0),
            },
            render::CornerRadii::uniform((radius - 1.0).max(0.0)),
        ),
    ]
}

/// `scheme://rest` → (`scheme`, `rest`) for the scheme chip; `None` for
/// addresses without one (`about:blank`, a half-typed host).
pub fn split_scheme(address: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = address.split_once("://")?;
    (!scheme.is_empty()
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '+'))
    .then_some((scheme, rest))
}

pub fn chrome_commands(chrome: ChromeState<'_>) -> Vec<render::DisplayCommand> {
    // Chrome rendering is intentionally separate from page rendering so scrolling never moves it.
    let width = chrome.viewport_width as f32;
    let input_empty = chrome.address_input.is_empty();
    let editing = chrome.address_bar_focused || chrome.address_bar_selected;
    // The placeholder only renders when the bar is empty AND not in select-all-on-focus mode,
    // so a user who clicks the bar to type sees an empty field instead of greyed text under
    // their cursor.
    let address_display = if input_empty {
        if chrome.address_bar_selected {
            String::new()
        } else {
            "Type an address".to_string()
        }
    } else {
        chrome.address_input.to_string()
    };
    let address_color = if input_empty {
        palette::faint()
    } else {
        palette::ink()
    };
    let address_box = address_bar_rect_with(width, chrome.extras.accessory_width);
    // Editing turns the field white with a darker edge; at rest it is a
    // panel-grey well (board 2). Blue is the agent's color, not focus.
    let (border_color, field_color) = if chrome.address_bar_focused {
        (palette::muted(), palette::page())
    } else {
        (palette::line(), palette::panel())
    };
    // The padlock and the text live in the same field, so the text origin
    // and the caret/selection highlight have to honour the same indent —
    // otherwise the caret would jump under the icon when the lock paints.
    let address_text_x = if chrome.is_https {
        HTTPS_ADDRESS_TEXT_X
    } else {
        ADDRESS_TEXT_X
    };

    let mut commands = vec![
        // Tab strip sits behind everything else and is the darker band of chrome.
        render::DisplayCommand::SolidRect(
            palette::strip(),
            layout::Rect {
                x: 0.0,
                y: 0.0,
                width,
                height: TAB_STRIP_HEIGHT,
            },
        ),
        // The toolbar is white like the page, set off by a 1px rule.
        render::DisplayCommand::SolidRect(
            palette::page(),
            layout::Rect {
                x: 0.0,
                y: TAB_STRIP_HEIGHT,
                width,
                height: TOOLBAR_HEIGHT,
            },
        ),
        render::DisplayCommand::SolidRect(
            palette::line(),
            layout::Rect {
                x: 0.0,
                y: CHROME_HEIGHT - 1.0,
                width,
                height: 1.0,
            },
        ),
    ];
    match chrome.strip {
        Some(strip) => {
            commands.extend(tab_strip::commands(strip, width));
            commands.extend(strip_status(&chrome, strip));
        }
        None => commands.extend(single_tab_commands(&chrome)),
    }
    commands.extend(framed_rect(
        address_box,
        ADDRESS_RADIUS,
        border_color,
        field_color,
    ));
    // What the field shows of an address: all of it when it fits, else its
    // start — its end, where the caret is, while it is typed in.
    let right = address_box.x + address_box.width - ADDRESS_TEXT_PAD;
    let inside = layout::Rect {
        x: address_text_x - 2.0,
        width: (right - address_text_x + 2.0).max(0.0),
        ..address_box
    };
    let typed_in = chrome.address_bar_focused && !chrome.address_bar_selected;
    let caret_offset = if typed_in && !input_empty {
        palette::text_width(&address_display, ADDRESS_FONT_SIZE, true, 400)
    } else {
        0.0
    };
    let address_text_x = address_text_x
        + if typed_in {
            (right - 1.0 - address_text_x - caret_offset).min(0.0)
        } else {
            0.0
        };
    let mut field = Vec::new();
    // At rest a non-https page shows its scheme as a chip and the rest of
    // the address after it; editing shows the raw text the person types.
    let chip = (!editing && !chrome.is_https && !input_empty)
        .then(|| split_scheme(chrome.address_input))
        .flatten();
    if let Some((scheme, rest)) = chip {
        let chip_width =
            palette::text_width(scheme, SCHEME_CHIP_FONT, true, 600) + SCHEME_CHIP_PAD * 2.0;
        let chip_rect = layout::Rect {
            x: address_box.x + 10.0,
            y: address_box.y + (address_box.height - SCHEME_CHIP_HEIGHT) / 2.0,
            width: chip_width,
            height: SCHEME_CHIP_HEIGHT,
        };
        field.extend(framed_rect(
            chip_rect,
            6.0,
            palette::line(),
            palette::page(),
        ));
        field.push(label(
            scheme,
            chip_rect.x + SCHEME_CHIP_PAD,
            palette::centered_text_y(chip_rect.y, chip_rect.height, SCHEME_CHIP_FONT),
            SCHEME_CHIP_FONT,
            palette::muted(),
            true,
            600,
        ));
        field.push(label(
            rest,
            chip_rect.x + chip_rect.width + 10.0,
            ADDRESS_TEXT_Y,
            ADDRESS_FONT_SIZE,
            address_color,
            true,
            palette::WEIGHT_REGULAR,
        ));
    } else {
        let shown = if !editing && chrome.is_https {
            split_scheme(&address_display).map_or(address_display.as_str(), |(_, rest)| rest)
        } else {
            address_display.as_str()
        };
        field.push(label(
            shown,
            address_text_x,
            ADDRESS_TEXT_Y,
            ADDRESS_FONT_SIZE,
            address_color,
            true,
            palette::WEIGHT_REGULAR,
        ));
    }
    commands.extend(nav_button_commands(
        back_button_rect(),
        true,
        chrome.can_go_back,
        chrome.hovered_action == Some(ChromeAction::Back),
    ));
    commands.extend(nav_button_commands(
        forward_button_rect(),
        false,
        chrome.can_go_forward,
        chrome.hovered_action == Some(ChromeAction::Forward),
    ));
    commands.extend(refresh_button_commands(
        refresh_button_rect(),
        chrome.hovered_action == Some(ChromeAction::Refresh),
    ));
    commands.extend(menu_button_commands(
        menu_button_rect(width),
        chrome.hovered_action == Some(ChromeAction::Menu),
        chrome.extras.menu_open,
    ));

    if chrome.address_bar_selected {
        let measured = palette::text_width(&address_display, ADDRESS_FONT_SIZE, true, 400);
        field.push(render::DisplayCommand::SolidRect(
            palette::agent_border(),
            layout::Rect {
                x: address_text_x - 2.0,
                y: ADDRESS_TEXT_Y - 1.0,
                width: (measured + 4.0).min((address_box.width - 8.0).max(0.0)),
                height: ADDRESS_FONT_SIZE * 1.2 + 2.0,
            },
        ));
        field.push(label(
            address_display,
            address_text_x,
            ADDRESS_TEXT_Y,
            ADDRESS_FONT_SIZE,
            palette::ink(),
            true,
            palette::WEIGHT_REGULAR,
        ));
    } else if chrome.show_caret {
        // Caret position is measured from the *actual input* (empty when only the
        // placeholder is showing), and uses cosmic-text's shaped advance in the
        // same monospace face so it lines up with where the text actually ends.
        field.push(render::DisplayCommand::SolidRect(
            palette::ink(),
            layout::Rect {
                x: address_text_x + caret_offset,
                y: ADDRESS_TEXT_Y,
                width: 1.0,
                height: ADDRESS_FONT_SIZE * 1.2,
            },
        ));
    }

    commands.push(render::DisplayCommand::ClipGroup(inside, field));

    if chrome.is_https {
        commands.extend(lock_icon_commands(address_box, palette::muted()));
    }

    commands
}

/// The strip of a browser with one tab and nothing in it to click: the tab,
/// and the status text at the right end, clear of it.
fn single_tab_commands(chrome: &ChromeState<'_>) -> Vec<render::DisplayCommand> {
    let width = chrome.viewport_width as f32;
    let tab_width = tab_width(width, chrome.extras.strip_reserved);
    let mut commands = vec![
        // Active tab paints in the toolbar's white so the two surfaces merge
        // along the bottom edge while the rounded top corners show on the
        // darker strip.
        render::DisplayCommand::RoundedRect(
            palette::page(),
            layout::Rect {
                x: TAB_X,
                y: TAB_Y,
                width: tab_width,
                height: TAB_HEIGHT,
            },
            render::CornerRadii {
                tl: TAB_RADIUS,
                tr: TAB_RADIUS,
                br: 0.0,
                bl: 0.0,
            },
        ),
    ];
    let title_x = if chrome.tab_favicon.is_some() {
        TAB_TITLE_X_WITH_FAVICON
    } else {
        TAB_TITLE_X
    };
    commands.push(label(
        clip_to_width(
            chrome.tab_title,
            TAB_X + tab_width - 12.0 - title_x,
            TAB_TITLE_FONT_SIZE,
        ),
        title_x,
        TAB_TITLE_Y,
        TAB_TITLE_FONT_SIZE,
        palette::ink(),
        false,
        palette::WEIGHT_REGULAR,
    ));
    // Status ("loaded", "loading…", errors) at the right end of the strip,
    // clear of the tab.
    if !chrome.status_text.is_empty() && chrome.extras.strip_reserved <= 0.0 {
        let status_width = render::measure_text_width(chrome.status_text, STATUS_FONT_SIZE);
        let status_x = width - 16.0 - status_width;
        if status_x > TAB_X + TAB_WIDTH + 12.0 {
            commands.push(label(
                chrome.status_text,
                status_x,
                palette::centered_text_y(TAB_Y, TAB_HEIGHT, STATUS_FONT_SIZE),
                STATUS_FONT_SIZE,
                chrome.status_color.color(),
                false,
                palette::WEIGHT_REGULAR,
            ));
        }
    }
    if let Some(favicon) = chrome.tab_favicon {
        commands.push(favicon_command(favicon, TAB_FAVICON_X, TAB_FAVICON_Y));
    }
    commands
}

/// The status text beside a window's tabs, cut to the room they leave.
fn strip_status(
    chrome: &ChromeState<'_>,
    strip: &tab_strip::TabStrip,
) -> Option<render::DisplayCommand> {
    if strip.reserved > 0.0 {
        return None;
    }
    let right = chrome.viewport_width as f32 - 16.0;
    let left = tab_strip::status_left(chrome.viewport_width as f32, strip.tabs.len());
    let text = clip_to_width(chrome.status_text, right - left, STATUS_FONT_SIZE);
    let width = render::measure_text_width(&text, STATUS_FONT_SIZE);
    (!text.is_empty()).then(|| {
        label(
            text,
            right - width,
            palette::centered_text_y(TAB_Y, TAB_HEIGHT, STATUS_FONT_SIZE),
            STATUS_FONT_SIZE,
            chrome.status_color.color(),
            false,
            palette::WEIGHT_REGULAR,
        )
    })
}

/// A tab's icon at (`x`, `y`).
pub(crate) fn favicon_command(favicon: &LoadedImage, x: f32, y: f32) -> render::DisplayCommand {
    render::DisplayCommand::Image(render::ImageCommand {
        x,
        y,
        width: TAB_FAVICON_SIZE,
        height: TAB_FAVICON_SIZE,
        pixels: favicon.pixels.clone(),
        source_x: 0.0,
        source_y: 0.0,
        tile: None,
        tint: None,
        repeat: false,
        opacity: 1.0,
    })
}

// Cut `text` with an ellipsis so it fits `max_width` at `size`. Every
// length tried is shaped anew, so few are, and short ones: a tab's title is
// often several times longer than its tab, and a page can change it at any
// time.
pub(crate) fn clip_to_width(text: &str, max_width: f32, size: f32) -> String {
    let fits = |text: &str| render::measure_text_width(text, size) <= max_width;
    let ends: Vec<usize> = text.char_indices().map(|(at, _)| at).collect();
    let cut = |chars: usize| format!("{}…", &text[..ends[chars]]);
    // Characters as wide as the text is high, and as narrow as they get.
    let wide = (max_width / size).max(0.0) as usize;
    let most = wide * 5 + 5;
    if ends.len() <= most && fits(text) {
        return text.to_string();
    }
    // `low` characters fit, `high` don't.
    let (mut low, mut high) = (0, ends.len().min(most));
    let mut guess = Some(wide);
    while low + 1 < high {
        let middle = (low + high) / 2;
        let chars = guess.take().unwrap_or(middle).clamp(low + 1, high - 1);
        if fits(&cut(chars)) {
            low = chars;
        } else {
            high = chars;
        }
    }
    if low > 0 {
        cut(low)
    } else if fits("…") {
        "…".to_string()
    } else {
        String::new()
    }
}

fn lock_icon_commands(address_box: layout::Rect, color: css::Color) -> Vec<render::DisplayCommand> {
    // Compact padlock anchored to the left of the address pill: a rounded
    // body sits a hair below center, three thin strokes form the U-shaped
    // shackle above it. Sized to fit comfortably in the 36px-tall bar
    // (~14px of total icon height) with the body's right edge clearing
    // `HTTPS_ADDRESS_TEXT_X` by ~5px so glyphs do not graze the metal.
    let cx = address_box.x + 14.0;
    let cy = address_box.y + address_box.height / 2.0;
    let body_width = 10.0;
    let body_height = 8.0;
    let body_x = cx - body_width / 2.0;
    let body_y = cy - 1.0;
    let shackle_width = 6.0;
    let shackle_height = 5.0;
    let shackle_x = cx - shackle_width / 2.0;
    let shackle_y = body_y - shackle_height;
    let stroke = 1.5;
    vec![
        render::DisplayCommand::RoundedRect(
            color,
            layout::Rect {
                x: body_x,
                y: body_y,
                width: body_width,
                height: body_height,
            },
            render::CornerRadii::uniform(1.5),
        ),
        // Left arm of the shackle.
        render::DisplayCommand::SolidRect(
            color,
            layout::Rect {
                x: shackle_x,
                y: shackle_y,
                width: stroke,
                height: shackle_height,
            },
        ),
        // Top of the shackle.
        render::DisplayCommand::SolidRect(
            color,
            layout::Rect {
                x: shackle_x,
                y: shackle_y,
                width: shackle_width,
                height: stroke,
            },
        ),
        // Right arm of the shackle.
        render::DisplayCommand::SolidRect(
            color,
            layout::Rect {
                x: shackle_x + shackle_width - stroke,
                y: shackle_y,
                width: stroke,
                height: shackle_height,
            },
        ),
    ]
}

fn hover_wash(rect: layout::Rect) -> render::DisplayCommand {
    render::DisplayCommand::RoundedRect(
        palette::panel(),
        rect,
        render::CornerRadii::uniform(BUTTON_RADIUS),
    )
}

fn nav_button_commands(
    rect: layout::Rect,
    pointing_left: bool,
    enabled: bool,
    hovered: bool,
) -> Vec<render::DisplayCommand> {
    // Toolbar buttons are flat by default and only paint a rounded wash on rollover.
    let mut commands = Vec::new();
    if hovered && enabled {
        commands.push(hover_wash(rect));
    }
    let icon_color = if enabled {
        palette::ink()
    } else {
        palette::disabled()
    };
    commands.extend(chevron_commands(rect, icon_color, pointing_left));
    commands
}

fn chevron_commands(
    rect: layout::Rect,
    color: css::Color,
    pointing_left: bool,
) -> Vec<render::DisplayCommand> {
    // A 16 px icon's chevron (board 2: "M10 3L5 8l5 5"): eleven 1px rows
    // offset from the center line, each 2px wide, forming a 2px-thick caret.
    let cx = rect.x + rect.width / 2.0;
    let cy = rect.y + rect.height / 2.0;
    (0i32..11)
        .map(|row| {
            let dy = row - 5;
            let offset = dy.unsigned_abs() as f32;
            let x = if pointing_left {
                cx - 3.0 + offset
            } else {
                cx + 1.0 - offset
            };
            render::DisplayCommand::SolidRect(
                color,
                layout::Rect {
                    x,
                    y: cy - 5.5 + row as f32,
                    width: 2.0,
                    height: 1.0,
                },
            )
        })
        .collect()
}

fn refresh_button_commands(rect: layout::Rect, hovered: bool) -> Vec<render::DisplayCommand> {
    // The board's 16 px icon (artifact "Agent Browser design", board
    // "Browser chrome"), centred in the 36 px button and drawn from the
    // board's own SVG through the engine's SVG rasterizer — the renderer
    // has no stroke primitive, and stamping the curve from squares never
    // matched the board (compat round 5, 1f).
    let mut commands = Vec::new();
    if hovered {
        commands.push(hover_wash(rect));
    }
    // The SVG raster is opaque (transparency lands on white), so the icon
    // carries the ground it sits on: the hover wash, or the toolbar.
    let ground = if hovered {
        palette::panel()
    } else {
        palette::page()
    };
    if let Some(pixels) = refresh_icon_pixels(palette::ink(), ground) {
        commands.push(render::DisplayCommand::Image(render::ImageCommand {
            x: rect.x + (rect.width - REFRESH_ICON_SIZE) / 2.0,
            y: rect.y + (rect.height - REFRESH_ICON_SIZE) / 2.0,
            width: REFRESH_ICON_SIZE,
            height: REFRESH_ICON_SIZE,
            pixels,
            source_x: 0.0,
            source_y: 0.0,
            tile: None,
            tint: None,
            repeat: false,
            opacity: 1.0,
        }));
    }
    commands
}

/// The refresh icon's box in CSS px (the board's 16 px icon).
const REFRESH_ICON_SIZE: f32 = 16.0;
/// The icon is rasterized at 2× so a Retina surface draws it 1:1; at 1×
/// the nearest-pixel scaler halves it (slightly rougher — accepted, 1f).
const REFRESH_ICON_RASTER: usize = 32;

fn hex(color: css::Color) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b)
}

/// The board's refresh SVG in `ink` on a `ground` square, decoded once per
/// colour pair on this thread. The key holds the colours, so a theme switch
/// or hover picks another entry rather than a stale one (tokens are
/// functions — AGENTS.md).
fn refresh_icon_pixels(ink: css::Color, ground: css::Color) -> Option<crate::resource::Pixels> {
    use crate::resource::Pixels;
    use std::cell::RefCell;
    type Key = ((u8, u8, u8), (u8, u8, u8));
    thread_local! {
        static CACHE: RefCell<Vec<(Key, Pixels)>> = const { RefCell::new(Vec::new()) };
    }
    let key: Key = ((ink.r, ink.g, ink.b), (ground.r, ground.g, ground.b));
    if let Some(hit) = CACHE.with(|cache| {
        cache
            .borrow()
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, pixels)| pixels.clone())
    }) {
        return Some(hit);
    }
    let svg = format!(
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{side}" height="{side}" viewBox="0 0 16 16">"#,
            r#"<rect width="16" height="16" fill="{ground}"/>"#,
            r#"<path d="M13 8a5 5 0 1 1-1.5-3.6M13 2.5v3h-3" fill="none" stroke="{ink}" "#,
            r#"stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>"#,
        ),
        side = REFRESH_ICON_RASTER,
        ground = hex(ground),
        ink = hex(ink),
    );
    let url = crate::url::Url {
        scheme: "http".into(),
        host: "chrome.invalid".into(),
        port: 80,
        path: "/refresh.svg".into(),
    };
    let image = crate::resource::decode_image(url, svg.as_bytes()).ok()?;
    debug_assert_eq!(
        (image.width, image.height),
        (REFRESH_ICON_RASTER, REFRESH_ICON_RASTER)
    );
    let pixels = image.pixels;
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        // Light/dark × rest/hover is four; a bound keeps an odd caller
        // from growing it without end.
        if cache.len() >= 8 {
            cache.remove(0);
        }
        cache.push((key, pixels.clone()));
    });
    Some(pixels)
}

fn menu_button_commands(
    rect: layout::Rect,
    hovered: bool,
    open: bool,
) -> Vec<render::DisplayCommand> {
    // Three vertical dots. Pressed (its menu open) it sits on a line-grey
    // wash, as on board 2b; otherwise only a hover wash.
    let mut commands = Vec::new();
    if open {
        commands.push(render::DisplayCommand::RoundedRect(
            palette::line(),
            rect,
            render::CornerRadii::uniform(BUTTON_RADIUS),
        ));
    } else if hovered {
        commands.push(hover_wash(rect));
    }

    let cx = rect.x + rect.width / 2.0;
    let cy = rect.y + rect.height / 2.0;
    let dot_size = 3.0;
    let spacing = 5.0;
    commands.extend((-1..=1i32).map(|i| {
        render::DisplayCommand::RoundedRect(
            palette::ink(),
            layout::Rect {
                x: cx - dot_size / 2.0,
                y: cy + (i as f32 * spacing) - dot_size / 2.0,
                width: dot_size,
                height: dot_size,
            },
            render::CornerRadii::uniform(dot_size / 2.0),
        )
    }));
    commands
}

/// The address field with no accessory slot (`mb-shell`).
pub fn address_bar_rect(viewport_width: f32) -> layout::Rect {
    address_bar_rect_with(viewport_width, 0.0)
}

/// The address field when `accessory_width` is reserved before ⋮.
pub fn address_bar_rect_with(viewport_width: f32, accessory_width: f32) -> layout::Rect {
    let menu_reserved = MENU_BUTTON_RIGHT_PAD + MENU_BUTTON_WIDTH + MENU_BUTTON_GAP;
    let accessory = if accessory_width > 0.0 {
        accessory_width + TOOLBAR_GAP
    } else {
        0.0
    };
    layout::Rect {
        x: ADDRESS_BOX_X,
        y: ADDRESS_BOX_Y,
        width: (viewport_width - ADDRESS_BOX_X - menu_reserved - accessory).max(0.0),
        height: ADDRESS_BOX_HEIGHT,
    }
}

/// Where the embedder paints its pill: right of the address field, left
/// of ⋮, toolbar-button height.
pub fn accessory_rect(viewport_width: f32, accessory_width: f32) -> layout::Rect {
    let menu = menu_button_rect(viewport_width);
    layout::Rect {
        x: menu.x - MENU_BUTTON_GAP - accessory_width,
        y: NAV_BUTTON_Y,
        width: accessory_width,
        height: NAV_BUTTON_HEIGHT,
    }
}

pub fn back_button_rect() -> layout::Rect {
    layout::Rect {
        x: BACK_BUTTON_X,
        y: NAV_BUTTON_Y,
        width: NAV_BUTTON_WIDTH,
        height: NAV_BUTTON_HEIGHT,
    }
}

pub fn forward_button_rect() -> layout::Rect {
    layout::Rect {
        x: FORWARD_BUTTON_X,
        y: NAV_BUTTON_Y,
        width: NAV_BUTTON_WIDTH,
        height: NAV_BUTTON_HEIGHT,
    }
}

pub fn refresh_button_rect() -> layout::Rect {
    layout::Rect {
        x: REFRESH_BUTTON_X,
        y: NAV_BUTTON_Y,
        width: NAV_BUTTON_WIDTH,
        height: NAV_BUTTON_HEIGHT,
    }
}

pub fn menu_button_rect(viewport_width: f32) -> layout::Rect {
    layout::Rect {
        x: viewport_width - MENU_BUTTON_RIGHT_PAD - MENU_BUTTON_WIDTH,
        y: NAV_BUTTON_Y,
        width: MENU_BUTTON_WIDTH,
        height: NAV_BUTTON_HEIGHT,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toolbar_rows_line_up() {
        assert_eq!(CHROME_HEIGHT, 96.0);
        // Buttons and the address field share one 36 px row, centred in the toolbar.
        assert_eq!(NAV_BUTTON_Y, TAB_STRIP_HEIGHT + 8.0);
        assert_eq!(ADDRESS_BOX_Y, NAV_BUTTON_Y);
        let refresh = refresh_button_rect();
        assert_eq!(ADDRESS_BOX_X, refresh.x + refresh.width + 6.0);
        // The active tab sits on the strip's bottom edge.
        assert_eq!(TAB_Y + TAB_HEIGHT, TAB_STRIP_HEIGHT);
    }

    #[test]
    fn the_accessory_slot_sits_between_the_address_field_and_the_menu() {
        let plain = address_bar_rect(900.0);
        let field = address_bar_rect_with(900.0, 180.0);
        let pill = accessory_rect(900.0, 180.0);
        let menu = menu_button_rect(900.0);
        assert_eq!(plain.width - field.width, 180.0 + 6.0);
        assert_eq!(field.x + field.width + 6.0, pill.x);
        assert_eq!(pill.x + pill.width + 6.0, menu.x);
        assert_eq!(address_bar_rect_with(900.0, 0.0), plain);
    }

    #[test]
    fn a_long_address_stays_in_its_field_and_shows_the_caret() {
        let address = format!("https://example.com/{}", "long/".repeat(60));
        let shown = |focused: bool, caret: bool| {
            let commands = chrome_commands(ChromeState {
                viewport_width: 500,
                address_input: &address,
                status_text: "",
                status_color: palette::Tone::Muted,
                address_bar_focused: focused,
                address_bar_selected: false,
                show_caret: caret,
                can_go_back: false,
                can_go_forward: false,
                hovered_action: None,
                tab_title: "",
                is_https: true,
                tab_favicon: None,
                strip: None,
                extras: ChromeExtras::default(),
            });
            let field = address_bar_rect(500.0);
            let inside = commands.iter().find_map(|command| match command {
                render::DisplayCommand::ClipGroup(clip, inside) => Some((*clip, inside.clone())),
                _ => None,
            });
            let (clip, inside) = inside.expect("the address is clipped");
            assert!(clip.x >= field.x && clip.x + clip.width <= field.x + field.width);
            let mut text = None;
            let mut caret = None;
            for command in inside {
                match command {
                    render::DisplayCommand::Text(t) => text = Some(t.x),
                    render::DisplayCommand::SolidRect(_, r) => caret = Some(r.x),
                    _ => {}
                }
            }
            if let Some(x) = caret {
                assert!(x > clip.x && x + 1.0 <= clip.x + clip.width, "{x}");
            }
            (text.unwrap(), caret)
        };
        let (at_rest, none) = shown(false, false);
        assert_eq!((at_rest, none), (HTTPS_ADDRESS_TEXT_X, None));
        let (typed, caret) = shown(true, true);
        assert!(typed < at_rest && caret.is_some());
        // The text stays where it is while the caret is out.
        assert_eq!(shown(true, false).0, typed);
    }

    #[test]
    fn the_chrome_paints_in_the_thread_theme_and_the_status_follows_it() {
        let state = ChromeState {
            viewport_width: 900,
            address_input: "http://127.0.0.1:8765/",
            status_text: "loaded",
            status_color: palette::Tone::Muted,
            address_bar_focused: false,
            address_bar_selected: false,
            show_caret: false,
            can_go_back: false,
            can_go_forward: false,
            hovered_action: None,
            tab_title: "Todo",
            is_https: false,
            tab_favicon: None,
            strip: None,
            extras: ChromeExtras::default(),
        };
        let fills = |commands: &[render::DisplayCommand]| -> Vec<css::Color> {
            commands
                .iter()
                .filter_map(|c| match c {
                    render::DisplayCommand::SolidRect(color, _) => Some(*color),
                    _ => None,
                })
                .collect()
        };
        let status = |commands: &[render::DisplayCommand]| {
            commands.iter().find_map(|c| match c {
                render::DisplayCommand::Text(t) if t.text == "loaded" => Some(t.color),
                _ => None,
            })
        };
        let light = chrome_commands(state);
        assert_eq!(
            fills(&light)[..2],
            [palette::LIGHT.strip, palette::LIGHT.page]
        );
        assert_eq!(status(&light), Some(palette::LIGHT.muted));
        let dark = palette::with_theme(palette::Theme::Dark, || chrome_commands(state));
        assert_eq!(fills(&dark)[..2], [palette::DARK.strip, palette::DARK.page]);
        assert_eq!(status(&dark), Some(palette::DARK.muted));
    }

    #[test]
    fn a_reserved_strip_slot_shrinks_the_tab_and_hides_the_status_only() {
        assert_eq!(tab_width(900.0, 0.0), TAB_WIDTH);
        let slot = strip_slot_rect(400.0, 228.0);
        assert_eq!(slot.x + slot.width, 400.0 - 12.0);
        assert!(slot.y + slot.height <= TAB_STRIP_HEIGHT);
        let tab = tab_width(400.0, 228.0);
        assert!(TAB_X + tab <= slot.x - 8.0 + 0.01);
        assert!(tab >= MIN_TAB_WIDTH);
        // Nothing below the strip moves: the toolbar keeps its rows.
        assert_eq!(CHROME_HEIGHT, TAB_STRIP_HEIGHT + TOOLBAR_HEIGHT);
    }

    #[test]
    fn a_text_is_cut_at_the_last_character_that_fits() {
        let one_by_one = |text: &str, width: f32| {
            let fits = |text: &str| render::measure_text_width(text, 13.0) <= width;
            if fits(text) {
                return text.to_string();
            }
            let mut chars: Vec<char> = text.chars().collect();
            while chars.pop().is_some() {
                let cut = chars.iter().collect::<String>() + "…";
                if fits(&cut) {
                    return cut;
                }
            }
            String::new()
        };
        let long = "아주 긴 제목 a b ".repeat(30);
        for text in ["", "a", "ab", "한글 제목", "a title of some length", &long] {
            for width in [-3.0, 0.0, 5.0, 12.0, 13.0, 40.0, 97.0, 200.0, 1000.0] {
                let clipped = clip_to_width(text, width, 13.0);
                assert_eq!(clipped, one_by_one(text, width), "{text} in {width}");
            }
        }
    }

    #[test]
    fn scheme_chip_splits_only_real_schemes() {
        assert_eq!(
            split_scheme("http://127.0.0.1:8765/"),
            Some(("http", "127.0.0.1:8765/"))
        );
        assert_eq!(split_scheme("about:blank"), None);
        assert_eq!(split_scheme("://x"), None);
        assert_eq!(split_scheme("a b://x"), None);
    }

    /// The refresh button painted on a toolbar-coloured canvas at `scale`,
    /// and a sampler for a point in the 16 px icon's own coordinates.
    fn refresh_button_pixels(hovered: bool, scale: f32) -> impl Fn(f32, f32) -> css::Color {
        let button = refresh_button_rect();
        let canvas = layout::Rect {
            x: 0.0,
            y: 0.0,
            width: button.x + button.width + 8.0,
            height: CHROME_HEIGHT,
        };
        let mut commands = vec![render::DisplayCommand::SolidRect(palette::page(), canvas)];
        commands.extend(refresh_button_commands(button, hovered));
        let commands = render::scale_display_list(&commands, scale);
        let width = (canvas.width * scale) as usize;
        let height = (canvas.height * scale) as usize;
        let pixels = render::rasterize(&commands, width, height);
        // The icon box is 16×16, centred in the 36×36 button.
        let origin_x = button.x + (button.width - 16.0) / 2.0;
        let origin_y = button.y + (button.height - 16.0) / 2.0;
        move |x, y| {
            let px = ((origin_x + x) * scale).floor() as usize;
            let py = ((origin_y + y) * scale).floor() as usize;
            let p = pixels[py * width + px];
            css::Color {
                r: (p >> 16) as u8,
                g: (p >> 8) as u8,
                b: p as u8,
                a: 255,
            }
        }
    }

    fn distance(a: css::Color, b: css::Color) -> u32 {
        a.r.abs_diff(b.r) as u32 + a.g.abs_diff(b.g) as u32 + a.b.abs_diff(b.b) as u32
    }

    /// `pixel` reads as the icon's ink rather than the ground behind it.
    fn inked(pixel: css::Color, ground: css::Color) -> bool {
        distance(pixel, palette::ink()) < distance(pixel, ground)
    }

    /// A point on the stroke's centre line reads as ink: one of the pixels
    /// touching it does. The board's points sit on pixel edges at 1×, where
    /// the nearest-pixel halving of the 2× raster keeps either side.
    fn inked_at(at: &impl Fn(f32, f32) -> css::Color, x: f32, y: f32, ground: css::Color) -> bool {
        const E: f32 = 0.01;
        [(-E, -E), (-E, E), (E, -E), (E, E)]
            .iter()
            .any(|(dx, dy)| inked(at(x + dx, y + dy), ground))
    }

    #[test]
    fn refresh_icon_matches_board_path() {
        // Board "Browser chrome": `M13 8a5 5 0 1 1-1.5-3.6M13 2.5v3h-3`,
        // stroke 1.6 — an open ring of radius 5 around (8, 8) and an L-shaped
        // arrow head at the top right.
        for scale in [1.0, 2.0] {
            let at = refresh_button_pixels(false, scale);
            let ground = palette::page();
            for (x, y, what) in [
                (3.0, 8.0, "left arc"),
                (8.0, 13.0, "bottom arc"),
                (13.0, 4.0, "arrow head, vertical"),
                (10.5, 5.5, "arrow head, horizontal"),
            ] {
                assert!(
                    inked_at(&at, x, y, ground),
                    "{what} ({x}, {y}) at {scale}x is {:?}",
                    at(x, y)
                );
            }
            assert_eq!(at(8.0, 8.0), ground, "ring centre at {scale}x");
            // Nothing outside the 16 px box: the button's corner is ground.
            assert_eq!(at(-8.0, -8.0), ground, "button corner at {scale}x");
        }
    }

    #[test]
    fn refresh_icon_follows_theme() {
        palette::with_theme(palette::Theme::Dark, || {
            for scale in [1.0, 2.0] {
                let at = refresh_button_pixels(false, scale);
                let ground = palette::DARK.page;
                assert!(inked_at(&at, 3.0, 8.0, ground), "light ink on the left arc");
                // No white square: the icon's own ground is the dark toolbar.
                for (x, y) in [(8.0, 8.0), (0.5, 0.5), (15.5, 15.5), (0.5, 15.5)] {
                    assert_eq!(at(x, y), ground, "({x}, {y}) at {scale}x");
                }
            }
        });
        // And back in Light the cached dark icon is not reused.
        let at = refresh_button_pixels(false, 1.0);
        assert_eq!(at(8.0, 8.0), palette::LIGHT.page);
        assert!(inked_at(&at, 3.0, 8.0, palette::LIGHT.page));
    }

    #[test]
    fn refresh_icon_background_matches_hover_wash() {
        for theme in [palette::Theme::Light, palette::Theme::Dark] {
            palette::with_theme(theme, || {
                for scale in [1.0, 2.0] {
                    let at = refresh_button_pixels(true, scale);
                    let wash = palette::panel();
                    // Inside the icon box and just outside it, the same wash.
                    for (x, y) in [
                        (8.0, 8.0),
                        (0.5, 0.5),
                        (15.5, 15.5),
                        (-2.0, 8.0),
                        (18.0, 8.0),
                    ] {
                        assert_eq!(at(x, y), wash, "{theme:?} ({x}, {y}) at {scale}x");
                    }
                    assert!(inked_at(&at, 3.0, 8.0, wash));
                }
            });
        }
    }
}
