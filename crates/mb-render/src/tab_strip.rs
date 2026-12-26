// The tab strip of a window with tabs (docs/tabs.md "열기·닫기·바꾸기"): where
// each tab, its `×` and the `+` are, what the pointer is over, and the
// paint commands. `mb-page`'s `Tabs` decides what a click there does; the
// front page draws the strip with the rest of its chrome (`chrome.rs`). A
// page without tabs (a replay) keeps the one-tab strip of `chrome.rs`.
//
// Where an embedder needs the strip for something of its own
// (`ChromeExtras::strip_reserved`), it is folded: the front tab, and one
// button that says how many there are.

use crate::{
    chrome::{
        self, TAB_FAVICON_SIZE, TAB_HEIGHT, TAB_RADIUS, TAB_STRIP_HEIGHT, TAB_TITLE_FONT_SIZE,
        TAB_WIDTH, TAB_X, TAB_Y, clip_to_width, favicon_command, label,
    },
    css,
    layout::Rect,
    palette,
    render::{CornerRadii, DisplayCommand},
    resource::LoadedImage,
};

/// Kept free at the right end for the status text, whether there is one or
/// not: a tab must not move away from under the pointer when it appears.
pub const STATUS_ROOM: f32 = 160.0;
/// Below this a tab shows its icon instead of its title.
pub const MIN_TITLE_WIDTH: f32 = 96.0;
/// Below this not even the front tab has room for its `×`.
const MIN_CLOSE_WIDTH: f32 = 24.0;
const NEW_BUTTON_SIZE: f32 = 28.0;
const NEW_BUTTON_GAP: f32 = 4.0;
const CLOSE_SIZE: f32 = 20.0;
const PAD: f32 = 12.0;
const MARK_SIZE: f32 = 8.0;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TabLabel {
    pub title: String,
    pub favicon: Option<LoadedImage>,
    pub mark: TabMark,
}

/// Whether a tab is one an agent works in: a dot before its title.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TabMark {
    #[default]
    None,
    Agent,
    /// The person has something to answer there.
    Asking,
}

impl TabMark {
    fn color(self) -> Option<css::Color> {
        match self {
            Self::None => None,
            Self::Agent => Some(palette::agent()),
            Self::Asking => Some(palette::person()),
        }
    }
}

/// What the strip shows: its tabs in order and the one in front.
#[derive(Debug, Clone, PartialEq)]
pub struct TabStrip {
    pub tabs: Vec<TabLabel>,
    pub front: usize,
    pub hovered: Option<StripPart>,
    /// The tab that stays: it has no `×`.
    pub kept: Option<usize>,
    /// Width at the right end that is the embedder's: folds the strip.
    pub reserved: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StripPart {
    Tab(usize),
    /// The `×` of a tab.
    Close(usize),
    /// The `+` after the last tab.
    New,
    /// The number of tabs, in a folded strip.
    Count,
}

/// Every tab's width: the full one until they no longer fit, then equal
/// shares of the room.
fn tab_width(window_width: f32, count: usize) -> f32 {
    let room = window_width - TAB_X - NEW_BUTTON_GAP - NEW_BUTTON_SIZE - STATUS_ROOM;
    (room / count.max(1) as f32).clamp(0.0, TAB_WIDTH)
}

pub fn tab_rect(window_width: f32, count: usize, index: usize) -> Rect {
    let width = tab_width(window_width, count);
    Rect {
        x: TAB_X + width * index as f32,
        y: TAB_Y,
        width,
        height: TAB_HEIGHT,
    }
}

/// The `×` of tab `index`: at the right of its title. A tab too narrow for a
/// title has one only while it is in front, in its icon's place — a click
/// on another narrow tab always means "show it".
pub fn close_rect(window_width: f32, count: usize, front: usize, index: usize) -> Option<Rect> {
    let tab = tab_rect(window_width, count, index);
    let x = if tab.width >= MIN_TITLE_WIDTH {
        tab.x + tab.width - 8.0 - CLOSE_SIZE
    } else if index == front && tab.width >= MIN_CLOSE_WIDTH {
        tab.x + (tab.width - CLOSE_SIZE) / 2.0
    } else {
        return None;
    };
    Some(Rect {
        x,
        y: tab.y + (tab.height - CLOSE_SIZE) / 2.0,
        width: CLOSE_SIZE,
        height: CLOSE_SIZE,
    })
}

pub fn new_tab_rect(window_width: f32, count: usize) -> Rect {
    let last = tab_rect(window_width, count, count.saturating_sub(1));
    Rect {
        x: last.x + last.width + NEW_BUTTON_GAP,
        y: last.y + (last.height - NEW_BUTTON_SIZE) / 2.0,
        width: NEW_BUTTON_SIZE,
        height: NEW_BUTTON_SIZE,
    }
}

/// What of a strip of `count` tabs is at a window point.
pub fn part_at(
    window_width: f32,
    count: usize,
    front: usize,
    (x, y): (f32, f32),
) -> Option<StripPart> {
    // Half-open: a point on the edge of two tabs is the right one's.
    let inside = |r: Rect| x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height;
    if inside(new_tab_rect(window_width, count)) {
        return Some(StripPart::New);
    }
    let index = (0..count).find(|&i| inside(tab_rect(window_width, count, i)))?;
    let close = close_rect(window_width, count, front, index).is_some_and(inside);
    Some(if close {
        StripPart::Close(index)
    } else {
        StripPart::Tab(index)
    })
}

/// The front tab of a folded strip, and its one button: the `+`, or how many
/// tabs there are when there are more.
pub fn folded_rects(window_width: f32, reserved: f32) -> (Rect, Rect) {
    let room = chrome::tab_width(window_width, reserved);
    let width = (room - NEW_BUTTON_GAP - NEW_BUTTON_SIZE).max(0.0);
    let tab = Rect {
        x: TAB_X,
        y: TAB_Y,
        width,
        height: TAB_HEIGHT,
    };
    let button = Rect {
        x: tab.x + tab.width + NEW_BUTTON_GAP,
        y: tab.y + (tab.height - NEW_BUTTON_SIZE) / 2.0,
        width: NEW_BUTTON_SIZE,
        height: NEW_BUTTON_SIZE,
    };
    (tab, button)
}

/// [`part_at`] in a folded strip.
pub fn folded_part_at(
    window_width: f32,
    reserved: f32,
    (count, front): (usize, usize),
    (x, y): (f32, f32),
) -> Option<StripPart> {
    let inside = |r: Rect| x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height;
    let (tab, button) = folded_rects(window_width, reserved);
    if inside(button) {
        Some(match count {
            1 => StripPart::New,
            _ => StripPart::Count,
        })
    } else {
        inside(tab).then_some(StripPart::Tab(front))
    }
}

/// Where the status text may start, after the `+`.
pub(crate) fn status_left(window_width: f32, count: usize) -> f32 {
    let new = new_tab_rect(window_width, count);
    new.x + new.width + 8.0
}

/// The tabs and the `+`, over the strip's ground.
pub fn commands(strip: &TabStrip, window_width: f32) -> Vec<DisplayCommand> {
    if strip.reserved > 0.0 {
        return folded_commands(strip, window_width);
    }
    let count = strip.tabs.len();
    let mut out = Vec::new();
    for (index, tab) in strip.tabs.iter().enumerate() {
        let rect = tab_rect(window_width, count, index);
        let close = close_rect(window_width, count, strip.front, index);
        let close = close.filter(|_| strip.kept != Some(index));
        tab_commands(strip, index, tab, (rect, close), &mut out);
        // A rule between two tabs that are both behind.
        let last = index + 1 == count;
        if index != strip.front && index + 1 != strip.front && !last {
            let rect = tab_rect(window_width, count, index);
            out.push(DisplayCommand::SolidRect(
                palette::frame(),
                Rect {
                    x: rect.x + rect.width - 1.0,
                    y: rect.y + 9.0,
                    width: 1.0,
                    height: rect.height - 18.0,
                },
            ));
        }
    }
    let new = new_tab_rect(window_width, count);
    if strip.hovered == Some(StripPart::New) {
        out.push(wash(new));
    }
    glyph("+", 18.0, new, &mut out);
    out
}

fn folded_commands(strip: &TabStrip, window_width: f32) -> Vec<DisplayCommand> {
    let mut out = Vec::new();
    let (tab, button) = folded_rects(window_width, strip.reserved);
    if let Some(label) = strip.tabs.get(strip.front) {
        tab_commands(strip, strip.front, label, (tab, None), &mut out);
    }
    let count = strip.tabs.len();
    if count == 1 {
        if strip.hovered == Some(StripPart::New) {
            out.push(wash(button));
        }
        glyph("+", 18.0, button, &mut out);
        return out;
    }
    let behind = strip.tabs.iter().enumerate();
    let asks = behind
        .filter(|(index, _)| *index != strip.front)
        .any(|(_, tab)| tab.mark == TabMark::Asking);
    let (border, fill, ink) = if asks {
        (
            palette::person_border(),
            palette::person_tint(),
            palette::person(),
        )
    } else {
        (palette::line(), palette::panel(), palette::muted())
    };
    out.extend(chrome::framed_rect(button, 8.0, border, fill));
    let text = count.to_string();
    glyph_in(&text, TAB_TITLE_FONT_SIZE, button, ink, &mut out);
    out
}

fn tab_commands(
    strip: &TabStrip,
    index: usize,
    tab: &TabLabel,
    (rect, close): (Rect, Option<Rect>),
    out: &mut Vec<DisplayCommand>,
) {
    let front = index == strip.front;
    let over = |part: StripPart| strip.hovered == Some(part);
    if front {
        // In the toolbar's white, so the two surfaces merge.
        out.push(DisplayCommand::RoundedRect(
            palette::page(),
            rect,
            CornerRadii {
                tl: TAB_RADIUS,
                tr: TAB_RADIUS,
                br: 0.0,
                bl: 0.0,
            },
        ));
    } else if over(StripPart::Tab(index)) || over(StripPart::Close(index)) {
        out.push(wash(Rect {
            x: rect.x + 2.0,
            y: rect.y + 3.0,
            width: (rect.width - 4.0).max(0.0),
            height: rect.height - 6.0,
        }));
    }
    let titled = rect.width >= MIN_TITLE_WIDTH || strip.reserved > 0.0;
    if titled || close.is_none() {
        let color = if front {
            palette::ink()
        } else {
            palette::muted()
        };
        let mut x = if titled {
            rect.x + PAD
        } else {
            rect.x + (rect.width - TAB_FAVICON_SIZE) / 2.0
        };
        let mark = tab.mark.color();
        if let Some(color) = mark {
            // (A narrow tab: over its icon's corner.)
            let (dot_x, dot_y) = if titled {
                (x, rect.y + (rect.height - MARK_SIZE) / 2.0)
            } else {
                (x - MARK_SIZE / 2.0, rect.y + 4.0)
            };
            let dot = Rect {
                x: dot_x.max(rect.x),
                y: dot_y,
                width: MARK_SIZE,
                height: MARK_SIZE,
            };
            let radii = CornerRadii::uniform(MARK_SIZE / 2.0);
            out.push(DisplayCommand::RoundedRect(color, dot, radii));
            if titled {
                x += MARK_SIZE + 8.0;
            }
        }
        if let Some(favicon) = &tab.favicon
            && rect.width >= TAB_FAVICON_SIZE
        {
            let y = rect.y + (rect.height - TAB_FAVICON_SIZE) / 2.0;
            out.push(favicon_command(favicon, x, y));
            x += TAB_FAVICON_SIZE + 8.0;
        }
        // A narrow tab without an icon: the title's first letter.
        let end = close.map_or(rect.x + rect.width - PAD, |close| close.x - 4.0);
        let text = match () {
            _ if titled => clip_to_width(&tab.title, end - x, TAB_TITLE_FONT_SIZE),
            _ if tab.favicon.is_none() => {
                let first: String = tab.title.chars().take(1).collect();
                clip_to_width(&first, rect.width, TAB_TITLE_FONT_SIZE)
            }
            _ => String::new(),
        };
        if !text.is_empty() {
            let y = palette::centered_text_y(rect.y, rect.height, TAB_TITLE_FONT_SIZE);
            let weight = palette::WEIGHT_REGULAR;
            out.push(label(text, x, y, TAB_TITLE_FONT_SIZE, color, false, weight));
        }
    }
    if let Some(close) = close {
        if over(StripPart::Close(index)) {
            out.push(DisplayCommand::RoundedRect(
                palette::line(),
                close,
                CornerRadii::uniform(CLOSE_SIZE / 2.0),
            ));
        }
        glyph("×", 15.0, close, out);
    }
}

fn wash(rect: Rect) -> DisplayCommand {
    DisplayCommand::RoundedRect(palette::panel(), rect, CornerRadii::uniform(8.0))
}

/// One character in the middle of a button.
fn glyph(text: &str, size: f32, button: Rect, out: &mut Vec<DisplayCommand>) {
    glyph_in(text, size, button, palette::muted(), out);
}

fn glyph_in(text: &str, size: f32, button: Rect, color: css::Color, out: &mut Vec<DisplayCommand>) {
    let width = palette::text_width(text, size, false, palette::WEIGHT_REGULAR);
    out.push(label(
        text,
        button.x + (button.width - width) / 2.0,
        palette::centered_text_y(button.y, button.height, size),
        size,
        color,
        false,
        palette::WEIGHT_REGULAR,
    ));
}

const _: () = assert!(TAB_Y + TAB_HEIGHT == TAB_STRIP_HEIGHT);

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOWS: [f32; 6] = [160.0, 320.0, 500.0, 800.0, 1280.0, 1920.0];

    fn strip(count: usize, front: usize) -> TabStrip {
        TabStrip {
            tabs: (0..count)
                .map(|i| TabLabel {
                    title: format!("Tab number {i} with a long title"),
                    ..TabLabel::default()
                })
                .collect(),
            front,
            hovered: None,
            kept: None,
            reserved: 0.0,
        }
    }

    fn middle(r: Rect) -> (f32, f32) {
        (r.x + r.width / 2.0, r.y + r.height / 2.0)
    }

    fn texts(commands: &[DisplayCommand]) -> Vec<(String, f32, f32)> {
        let text = |c: &DisplayCommand| match c {
            DisplayCommand::Text(t) => {
                let width = crate::render::measure_text_width(&t.text, t.font_size);
                Some((t.text.clone(), t.x, t.x + width))
            }
            _ => None,
        };
        commands.iter().filter_map(text).collect()
    }

    #[test]
    fn every_part_is_hit_where_it_is_drawn() {
        for window in WINDOWS {
            for count in [1, 2, 5, 20] {
                for front in [0, count - 1] {
                    let at = |r| part_at(window, count, front, middle(r));
                    assert_eq!(at(new_tab_rect(window, count)), Some(StripPart::New));
                    for i in 0..count {
                        let tab = tab_rect(window, count, i);
                        if let Some(close) = close_rect(window, count, front, i) {
                            assert_eq!(at(close), Some(StripPart::Close(i)));
                        } else if tab.width > 0.0 {
                            assert_eq!(at(tab), Some(StripPart::Tab(i)));
                        }
                    }
                }
            }
        }
        // Not the strip: beside the tabs, and the toolbar under them.
        assert_eq!(part_at(1280.0, 1, 0, (700.0, 30.0)), None);
        assert_eq!(part_at(1280.0, 1, 0, (30.0, TAB_STRIP_HEIGHT)), None);
    }

    #[test]
    fn the_status_keeps_its_room_however_many_tabs_there_are() {
        for window in [320.0, 500.0, 800.0, 1280.0, 1920.0] {
            for count in 1..=20 {
                assert!(status_left(window, count) <= window - STATUS_ROOM + 8.0 + 0.01);
            }
        }
        assert_eq!(tab_rect(1280.0, 1, 0).width, TAB_WIDTH);
    }

    #[test]
    fn only_the_front_one_of_narrow_tabs_can_be_closed_with_a_click() {
        assert!(tab_rect(800.0, 20, 0).width < MIN_TITLE_WIDTH);
        for i in 0..20 {
            assert_eq!(close_rect(800.0, 20, 3, i).is_some(), i == 3);
        }
        for i in 0..3 {
            assert!(close_rect(1280.0, 3, 1, i).is_some());
        }
    }

    #[test]
    fn a_title_stays_in_its_tab_and_a_narrow_tab_shows_a_letter() {
        let wide = commands(&strip(3, 1), 900.0);
        let titles: Vec<_> = texts(&wide)
            .into_iter()
            .filter(|(t, ..)| t.starts_with("Tab"))
            .collect();
        assert_eq!(titles.len(), 3);
        for (i, (text, left, right)) in titles.iter().enumerate() {
            let tab = tab_rect(900.0, 3, i);
            let close = close_rect(900.0, 3, 1, i).unwrap();
            assert!(text.ends_with('…'), "{text}");
            assert!(*left >= tab.x && *right <= close.x, "{text}");
        }
        let narrow = texts(&commands(&strip(20, 0), 800.0));
        let letters = narrow.iter().filter(|(t, ..)| t == "T").count();
        let closes = narrow.iter().filter(|(t, ..)| t == "×").count();
        assert_eq!((letters, closes), (19, 1));
    }

    #[test]
    fn the_tab_that_stays_has_no_close_button_and_a_dot() {
        let mut strip = strip(2, 0);
        strip.kept = Some(0);
        strip.tabs[0].mark = TabMark::Agent;
        let drawn = commands(&strip, 900.0);
        let closes = texts(&drawn).iter().filter(|(t, ..)| t == "×").count();
        assert_eq!(closes, 1);
        let dots = |color| {
            let dot = |c: &&DisplayCommand| matches!(c, DisplayCommand::RoundedRect(c, r, _) if *c == color && r.width == MARK_SIZE);
            drawn.iter().filter(dot).count()
        };
        assert_eq!((dots(palette::agent()), dots(palette::person())), (1, 0));
    }

    #[test]
    fn a_folded_strip_shows_the_front_tab_and_how_many_there_are() {
        let (width, reserved) = (480.0, 320.0);
        let (tab, button) = folded_rects(width, reserved);
        let slot = chrome::strip_slot_rect(width, reserved);
        assert!(tab.width > 40.0 && button.x + button.width <= slot.x);
        let at = |count, point| folded_part_at(width, reserved, (count, 0), point);
        assert_eq!(at(3, middle(tab)), Some(StripPart::Tab(0)));
        assert_eq!(at(3, middle(button)), Some(StripPart::Count));
        assert_eq!(at(1, middle(button)), Some(StripPart::New));

        let mut strip = strip(3, 0);
        strip.reserved = reserved;
        let words = |strip: &TabStrip| -> Vec<String> {
            let drawn = texts(&commands(strip, width));
            drawn.into_iter().map(|(text, ..)| text).collect()
        };
        assert_eq!(words(&strip)[1], "3");
        let calm = commands(&strip, width);
        strip.tabs[2].mark = TabMark::Asking;
        assert_ne!(
            commands(&strip, width),
            calm,
            "a tab that is not shown asks"
        );
        strip.tabs.truncate(1);
        assert_eq!(words(&strip)[1], "+");
    }
}
