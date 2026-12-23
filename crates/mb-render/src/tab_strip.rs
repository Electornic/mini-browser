// The tab strip of a window with tabs (docs/tabs.md "열기·닫기·바꾸기"): where
// each tab, its `×` and the `+` are, what the pointer is over, and the
// paint commands. `mb-page`'s `Tabs` decides what a click there does; the
// front page draws the strip with the rest of its chrome (`chrome.rs`). A
// browser without tabs (`mb-mcp`) keeps the one-tab strip of `chrome.rs`.

use crate::{
    chrome::{
        TAB_FAVICON_SIZE, TAB_HEIGHT, TAB_RADIUS, TAB_STRIP_HEIGHT, TAB_TITLE_FONT_SIZE, TAB_WIDTH,
        TAB_X, TAB_Y, clip_to_width, favicon_command, label,
    },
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

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TabLabel {
    pub title: String,
    pub favicon: Option<LoadedImage>,
}

/// What the strip shows: its tabs in order and the one in front.
#[derive(Debug, Clone, PartialEq)]
pub struct TabStrip {
    pub tabs: Vec<TabLabel>,
    pub front: usize,
    pub hovered: Option<StripPart>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StripPart {
    Tab(usize),
    /// The `×` of a tab.
    Close(usize),
    /// The `+` after the last tab.
    New,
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

/// Where the status text may start, after the `+`.
pub(crate) fn status_left(window_width: f32, count: usize) -> f32 {
    let new = new_tab_rect(window_width, count);
    new.x + new.width + 8.0
}

/// The tabs and the `+`, over the strip's ground.
pub fn commands(strip: &TabStrip, window_width: f32) -> Vec<DisplayCommand> {
    let count = strip.tabs.len();
    let mut out = Vec::new();
    for (index, tab) in strip.tabs.iter().enumerate() {
        tab_commands(strip, window_width, index, tab, &mut out);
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

fn tab_commands(
    strip: &TabStrip,
    window_width: f32,
    index: usize,
    tab: &TabLabel,
    out: &mut Vec<DisplayCommand>,
) {
    let count = strip.tabs.len();
    let rect = tab_rect(window_width, count, index);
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
    let close = close_rect(window_width, count, strip.front, index);
    let titled = rect.width >= MIN_TITLE_WIDTH;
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
        if let Some(favicon) = &tab.favicon
            && rect.width >= TAB_FAVICON_SIZE
        {
            let y = rect.y + (rect.height - TAB_FAVICON_SIZE) / 2.0;
            out.push(favicon_command(favicon, x, y));
            x += TAB_FAVICON_SIZE + 8.0;
        }
        // A narrow tab without an icon: the title's first letter.
        let text = match close.filter(|_| titled) {
            Some(close) => clip_to_width(&tab.title, close.x - 4.0 - x, TAB_TITLE_FONT_SIZE),
            None if tab.favicon.is_none() => {
                let first: String = tab.title.chars().take(1).collect();
                clip_to_width(&first, rect.width, TAB_TITLE_FONT_SIZE)
            }
            None => String::new(),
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
    let width = palette::text_width(text, size, false, palette::WEIGHT_REGULAR);
    out.push(label(
        text,
        button.x + (button.width - width) / 2.0,
        palette::centered_text_y(button.y, button.height, size),
        size,
        palette::muted(),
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
                    favicon: None,
                })
                .collect(),
            front,
            hovered: None,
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
}
