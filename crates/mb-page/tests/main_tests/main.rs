use std::collections::HashMap;

use mb_page::{
    chrome::{
        ADDRESS_BOX_HEIGHT, ADDRESS_BOX_X, ADDRESS_BOX_Y, BACK_BUTTON_X, CHROME_HEIGHT,
        ChromeAction, MENU_BUTTON_GAP, MENU_BUTTON_RIGHT_PAD, MENU_BUTTON_WIDTH, NAV_BUTTON_Y,
        address_bar_rect, back_button_rect, menu_button_rect, refresh_button_rect,
    },
    css, html, input, layout,
    navigation::{describe_network_error, error_document, text_document},
    net, render, resource,
    state::{BrowserState, HistoryEntry, page_step},
    style,
    view::{
        LinkTarget, collect_link_targets, compute_hovered_dom_path, document_height,
        link_decoration_commands, point_in_rect,
    },
};

mod activation;
mod chrome;
mod focus_links;
mod forms;
mod fragment_scroll;
mod images;
mod ime;
mod input_events;
mod key_events;
mod live_qa;
mod loading;
mod page_clicks;
mod pointer;
mod scripts;
mod scrolling;
mod textarea;
mod typing;
mod view_paths;

fn browser_with_html(html: &str) -> BrowserState {
    BrowserState::new(
        "about:blank".into(),
        html.into(),
        String::new(),
        HashMap::new(),
        Vec::new(),
        HashMap::new(),
        None,
        "",
    )
}

fn browser_with_html_and_css(html: &str, css: &str) -> BrowserState {
    BrowserState::new(
        "about:blank".into(),
        html.into(),
        css.into(),
        HashMap::new(),
        Vec::new(),
        HashMap::new(),
        None,
        "",
    )
}

fn click_at(browser: &mut BrowserState, x: f32, y: f32) {
    let _ = browser.display_list(
        800,
        600,
        &input::WindowInput {
            mouse_position: Some((x, CHROME_HEIGHT + y)),
            left_mouse_pressed: true,
            left_mouse_held: true,
            ..input::WindowInput::default()
        },
    );
    let _ = browser.display_list(
        800,
        600,
        &input::WindowInput {
            mouse_position: Some((x, CHROME_HEIGHT + y)),
            ..input::WindowInput::default()
        },
    );
}

/// The current frame's computed `prop` of the element with `id`
/// (`None` = no such styled element, or the property is unset).
fn frame_value(browser: &BrowserState, id: &str, prop: &str) -> Option<css::Value> {
    fn find<'a>(node: &'a style::StyledNode, id: &str) -> Option<&'a style::StyledNode> {
        if let mb_page::dom::NodeType::Element(e) = &node.node_type
            && e.attributes.get("id").is_some_and(|v| v == id)
        {
            return Some(node);
        }
        node.children.iter().find_map(|c| find(c, id))
    }
    fn walk<'a>(b: &'a layout::LayoutBox, id: &str) -> Option<&'a style::StyledNode> {
        let own = match &b.box_type {
            layout::BoxType::BlockNode(n)
            | layout::BoxType::FlexNode(n)
            | layout::BoxType::GridNode(n)
            | layout::BoxType::TableNode(n) => find(n, id),
            layout::BoxType::AnonymousBlock => None,
        };
        own.or_else(|| b.children.iter().find_map(|c| walk(c, id)))
    }
    let view = browser.current_view()?;
    walk(&view.layout_root, id).and_then(|n| n.value(prop).cloned())
}

fn frame(browser: &mut BrowserState) {
    let _ = browser.display_list(800, 600, &input::WindowInput::default());
}

fn press_tab(browser: &mut BrowserState) {
    let _ = browser.display_list(
        800,
        600,
        &input::WindowInput {
            tab_pressed: true,
            ..input::WindowInput::default()
        },
    );
    frame(browser);
}

const ACT_BASE: &str = "http://127.0.0.1:9/page";

/// A page with `html`, its URL set (fragment links stay same-document,
/// so nothing touches the network) and one frame laid out.
fn act_page(html: &str) -> BrowserState {
    act_page_css(html, "")
}

fn act_page_css(html: &str, css: &str) -> BrowserState {
    let css = format!(
        "a, button, input, summary, label, p {{ display: block; height: 20px; margin: 0; }} {css}"
    );
    // One root: Tab walks the last root of a fragment.
    let mut b = browser_with_html_and_css(&format!("<div>{html}</div>"), &css);
    b.current_url = Some(net::Url::parse(ACT_BASE).unwrap());
    b.address_bar_focused = false;
    frame(&mut b);
    b
}

fn act_js(b: &mut BrowserState, source: &str) -> String {
    b.js.execute(source).unwrap()
}

fn act_focused_id(b: &BrowserState) -> Option<String> {
    let id = b.focused_element()?;
    let document = b.parsed_document.borrow();
    document.element_data(id)?.attributes.get("id").cloned()
}

/// Tab until the element with `id` has focus.
fn act_focus(b: &mut BrowserState, id: &str) {
    for _ in 0..20 {
        if act_focused_id(b).as_deref() == Some(id) {
            return;
        }
        press_tab(b);
    }
    panic!("Tab never reached #{id}");
}

/// One frame carrying `input` (no settle frame after it).
fn act_key(b: &mut BrowserState, input: input::WindowInput) {
    let _ = b.display_list(800, 600, &input);
}

fn act_url(b: &BrowserState) -> String {
    b.current_url
        .as_ref()
        .map(|u| u.to_string())
        .unwrap_or_default()
}

/// The viewport point (page area) in the middle of `#id`.
fn ptr_point(b: &mut BrowserState, id: &str) -> (f32, f32) {
    let at = act_js(
        b,
        &format!(
            "var r = document.getElementById('{id}').getBoundingClientRect(); \
                 (r.left + 10) + ',' + (r.top + r.height / 2)"
        ),
    );
    let (x, y) = at.trim_matches('"').split_once(',').unwrap();
    (x.parse().unwrap(), y.parse().unwrap())
}

/// One frame with the pointer at page point `at` (`None` = no pointer).
fn ptr_frame(
    b: &mut BrowserState,
    at: Option<(f32, f32)>,
    pressed: bool,
    held: bool,
    from_agent: bool,
) {
    let _ = b.display_list(
        800,
        600,
        &input::WindowInput {
            mouse_position: at.map(|(x, y)| (x, y + CHROME_HEIGHT)),
            left_mouse_pressed: pressed,
            left_mouse_held: held,
            from_agent,
            ..input::WindowInput::default()
        },
    );
}

fn take_log(b: &mut BrowserState) -> String {
    act_js(b, "take()").trim_matches('"').to_string()
}

/// `#outer` (100px, auto) holds 280px of content (range 180): `#inner`
/// (60px, auto, 200px of content with `#deep` at 150px) after 20px,
/// then `#mid` at 240px. `#hid` (50px, hidden) below; then 2000px of page.
const SCR_PAGE: &str = concat!(
    r#"<div id="outer"><div id="pad"></div>"#,
    r##"<div id="inner"><div id="gap"></div><a id="deep" href="#deep">Deep</a></div>"##,
    r##"<a id="mid" href="#mid">Mid</a></div>"##,
    r#"<div id="hid"><div id="hidfill">x</div></div><div id="tail"></div>"#
);

const SCR_CSS: &str = concat!(
    "#outer { height: 100px; overflow: auto; } #pad { height: 20px; } ",
    "#inner { height: 60px; overflow: auto; } #gap { height: 150px; } ",
    "#deep { height: 50px; } #mid { margin-top: 160px; height: 40px; } ",
    "#hid { height: 50px; overflow: hidden; } #hidfill { height: 200px; } ",
    "#tail { height: 2000px; }"
);

fn scr_page(extra: &str) -> BrowserState {
    act_page_css(&format!("{SCR_PAGE}{extra}"), SCR_CSS)
}

fn pre(text: &str) -> input::ImeEvent {
    input::ImeEvent::Preedit(text.into(), Some((text.len(), text.len())))
}

fn commit(text: &str) -> input::ImeEvent {
    input::ImeEvent::Commit(text.into())
}
