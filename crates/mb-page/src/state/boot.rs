use super::*;

use crate::navigation::escape_html;
use crate::recent::{RecentEntry, RecentStore};

/// How many recent visits the start page lists.
const START_RECENT: usize = 5;
/// Longest title shown in a recent row, in characters (no `text-overflow`
/// in the engine — cut here instead).
const START_TITLE_CHARS: usize = 28;
/// Longest address shown in a recent row, in characters.
const START_URL_CHARS: usize = 56;

/// The start page (compat round 7 stage 5, design board "11 · Start page"):
/// the mark, a line on what this is, the person's recent visits (none on a
/// first run) and how to let an agent drive. mb-shell has no MCP server, so
/// the card shows the command that starts one instead of a live endpoint.
pub fn start_page(recent: &[RecentEntry]) -> (String, String) {
    let mut rows = String::new();
    for entry in recent.iter().take(START_RECENT) {
        let shown = display_url(&entry.url);
        let title = if entry.title.is_empty() {
            shown.split('/').next().unwrap_or("").to_string()
        } else {
            entry.title.clone()
        };
        rows.push_str(&format!(
            r#"<a class="row" href="{href}"><span class="name">{title}</span><span class="url">{url}</span></a>"#,
            href = escape_html(&entry.url),
            title = escape_html(&cut(&title, START_TITLE_CHARS)),
            url = escape_html(&cut(&shown, START_URL_CHARS)),
        ));
    }
    let recent_block = if rows.is_empty() {
        String::new()
    } else {
        format!(
            r#"<section class="recent"><h2>Recent</h2><nav class="list">{rows}</nav></section>"#
        )
    };
    let html = format!(
        r##"<!DOCTYPE html>
<html lang="en"><head><title>New tab</title></head>
<body><main class="start">
  <div class="intro">
    <div class="brand">
      <svg width="64" height="40" viewBox="0 0 64 40" role="img" aria-label="Agent Browser mark">
        <rect x="10" y="6" width="44" height="28" rx="6" fill="none" stroke="#15171C" stroke-width="4"/>
        <line x1="10" y1="14" x2="54" y2="14" stroke="#15171C" stroke-width="4"/>
        <circle cx="24" cy="24" r="5" fill="#2D5BE3"/>
        <circle cx="40" cy="24" r="5" fill="none" stroke="#D9670B" stroke-width="3"/>
      </svg>
      <h1>Agent Browser</h1>
    </div>
    <p class="lead">A browser an agent can drive while you watch. Type an address above to use it on your own.</p>
    {recent_block}
  </div>
  <aside class="card">
    <div class="card-title"><span class="dot"></span><span>Let an agent drive</span></div>
    <p>This window has no agent connection. Start the browser from its MCP server and an agent can open pages, read them and act &#8212; you approve the risky moves.</p>
    <div class="field"><span class="label">Run</span><code>mb-mcp --window --http</code></div>
    <div class="field"><span class="label">Endpoint</span><code>127.0.0.1:7333/mcp</code></div>
    <p class="small">Only this machine can connect. Started that way, the browser&#8217;s own panel copies the setup command &#8212; the token goes to your clipboard, never on screen in full.</p>
  </aside>
</main></body></html>"##
    );
    (html, START_CSS.to_string())
}

// Colors and sizes are the design's (palette LIGHT: ink #15171C, muted
// #4A5060, line #E2E4E8, panel #F4F5F7, agent blue #2D5BE3). Only what the
// engine draws: boxes, round corners, 1px lines, text.
const START_CSS: &str = r#"
html, body { margin: 0; background-color: #F4F5F7; }
body { font-family: Inter, system-ui, sans-serif; color: #15171C; }
.start {
    display: flex; flex-wrap: wrap; align-items: flex-start; gap: 40px 48px;
    max-width: 960px; margin: 0 auto; padding: 72px 64px 48px;
}
.intro { flex: 1 1 360px; display: flex; flex-direction: column; gap: 28px; min-width: 0; }
.brand { display: flex; align-items: center; gap: 14px; margin-bottom: -16px; }
h1 { margin: 0; font-size: 34px; font-weight: 700; }
.lead { margin: 0; font-size: 16px; line-height: 1.5; color: #4A5060; }
.recent { display: flex; flex-direction: column; gap: 10px; }
h2 { margin: 0; font-size: 13px; font-weight: 600; color: #4A5060; }
.list {
    display: flex; flex-direction: column; background-color: #FFFFFF;
    border: 1px solid #E2E4E8; border-radius: 12px;
}
.row {
    display: flex; align-items: center; gap: 12px; height: 52px; box-sizing: border-box;
    padding: 0 16px; color: #15171C; text-decoration: none; border-top: 1px solid #E2E4E8;
}
.row:first-child { border-top: 0; }
.row:hover { background-color: #EEF2FD; }
.name { flex: 0 0 200px; font-size: 14px; font-weight: 500; white-space: nowrap; overflow: hidden; }
.url {
    flex: 1 1 auto; font-family: "JetBrains Mono", ui-monospace, monospace; font-size: 13px;
    color: #4A5060; white-space: nowrap; overflow: hidden;
}
.card {
    flex: 0 0 340px; box-sizing: border-box; background-color: #FFFFFF;
    border: 1px solid #E2E4E8; border-radius: 14px; padding: 20px;
    display: flex; flex-direction: column; gap: 14px;
}
.card-title { display: flex; align-items: center; gap: 8px; font-size: 15px; font-weight: 700; }
.dot {
    display: block; width: 8px; height: 8px; box-sizing: border-box;
    border: 2px solid #8A909C; border-radius: 999px;
}
.card p { margin: 0; font-size: 13px; line-height: 1.5; color: #4A5060; }
.card p.small { font-size: 12px; }
.field { display: flex; flex-direction: column; gap: 4px; }
.label { font-size: 12px; color: #4A5060; }
code {
    font-family: "JetBrains Mono", ui-monospace, monospace; font-size: 13px; color: #15171C;
    background-color: transparent; padding: 0;
}
"#;

// `https://example.com/` → `example.com`, `http://h:8765/a` → `h:8765/a`,
// with `%XX` escapes shown as the text they spell (when it is UTF-8).
fn display_url(url: &str) -> String {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    let rest = match rest.split_once('/') {
        Some((host, "")) => host,
        _ => rest,
    };
    percent_decoded(rest).unwrap_or_else(|| rest.to_string())
}

fn percent_decoded(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match (bytes.get(i), bytes.get(i + 1), bytes.get(i + 2)) {
            (Some(b'%'), Some(&hi), Some(&lo)) if hex(hi).is_some() && hex(lo).is_some() => {
                out.push((hex(hi)? * 16 + hex(lo)?) as u8);
                i += 3;
            }
            (Some(&b), _, _) => {
                out.push(b);
                i += 1;
            }
            _ => break,
        }
    }
    let decoded = String::from_utf8(out).ok()?;
    // A decoded control character would read as a different address.
    (!decoded.chars().any(char::is_control)).then_some(decoded)
}

fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

/// mb-shell's first page: `argv[1]` as the start URL, else the start page
/// with the person's recent visits. The window records every page it lands
/// on in the same list ([`RecentStore::default_location`]).
pub fn load_initial_state() -> BrowserState {
    person_tab(env::args().nth(1), Session::default())
}

/// The page of a new tab in mb-shell's window: the start page.
pub fn new_tab(session: &Session) -> BrowserState {
    person_tab(None, session.clone())
}

fn person_tab(start_url: Option<String>, session: Session) -> BrowserState {
    start_state(
        start_url,
        StartOptions {
            progressive: true,
            system_fonts: true,
            recent: RecentStore::default_location(),
            session,
            owner: TabOwner::Person,
        },
    )
}

/// The first page for a start URL (or the new-tab page for `None`). The
/// URL loads synchronously, then lands through the same install an
/// in-window navigation uses ([`BrowserState::land_load`]) — in place,
/// with no history entry before it.
pub fn initial_state(start_url: Option<String>) -> BrowserState {
    initial_state_with(start_url, false)
}

/// [`initial_state`] for a window (`progressive` — compat round 7 4b): the
/// start URL lands before its images, which arrive on later frames, and so
/// does every navigation after it ([`BrowserState::set_progressive_load`]).
pub fn initial_state_with(start_url: Option<String>, progressive: bool) -> BrowserState {
    start_state(
        start_url,
        StartOptions {
            progressive,
            ..StartOptions::default()
        },
    )
}

/// The page of a new tab of the person's beside an agent's: an empty one, with
/// the address bar ready. No visits are listed or recorded.
pub fn empty_tab(session: &Session, system_fonts: bool) -> BrowserState {
    let mut state = start_state(
        None,
        StartOptions {
            progressive: true,
            system_fonts,
            session: session.clone(),
            owner: TabOwner::Person,
            ..StartOptions::default()
        },
    );
    state.start_blank();
    state.address_bar_focused = true;
    state
}

/// An agent's page, on nothing yet.
pub fn agent_tab(session: &Session) -> BrowserState {
    let html = "<html><body></body></html>".into();
    let (session, owner) = (session.clone(), TabOwner::Agent);
    first_page((session, owner), "about:blank".into(), html, String::new())
}

/// How [`start_state`] opens the first page.
#[derive(Default)]
pub struct StartOptions {
    /// See [`initial_state_with`].
    pub progressive: bool,
    /// See [`BrowserState::set_system_fonts`].
    pub system_fonts: bool,
    /// Records visits here (and lists them on the start page). Only a
    /// person's window passes one.
    pub recent: Option<RecentStore>,
    /// The session it is a tab of (default: a new one).
    pub session: Session,
    pub owner: TabOwner,
}

/// The first page of a new tab: `raw_url` in the address bar over `html`.
fn first_page(
    tab: (Session, TabOwner),
    raw_url: String,
    html: String,
    css: String,
) -> BrowserState {
    BrowserState::first_page(
        HistoryEntry {
            address_input: raw_url,
            document_html: html,
            stylesheet: css,
            images: HashMap::new(),
            font_data: Vec::new(),
            font_files: crate::fonts::FontFiles::default(),
            external_scripts: HashMap::new(),
            current_url: None,
            status_text: String::new(),
            status_color: crate::palette::Tone::Ink,
            content_language: None,
            link_sheets: HashMap::new(),
            opener_policy: Default::default(),
            favicon: None,
            due: Default::default(),
        },
        tab,
        js::JsOptions::default(),
        DEFAULT_SCRIPT_VIEWPORT,
        None,
    )
}

pub fn start_state(start_url: Option<String>, options: StartOptions) -> BrowserState {
    let StartOptions {
        progressive,
        system_fonts,
        recent,
        session,
        owner,
    } = options;
    let Some(raw_url) = start_url else {
        let listed = recent.as_ref().map(RecentStore::load).unwrap_or_default();
        let (html, css) = start_page(&listed);
        // The start page leaves the address bar empty so its placeholder
        // shows rather than a URL the person appears to have typed.
        let mut state = first_page((session, owner), String::new(), html, css);
        state.own_by(owner);
        // For what is opened from it.
        state.set_progressive_load(progressive);
        state.set_recent_store(recent);
        state.set_system_fonts(system_fonts);
        // Now, not in the window's first frame.
        state.sync_fonts();
        return state;
    };
    let mut state = first_page(
        (session, owner),
        raw_url.clone(),
        String::new(),
        String::new(),
    );
    // (Before its document: that has its place among the tabs.)
    state.own_by(owner);
    state.set_progressive_load(progressive);
    state.set_system_fonts(system_fonts);
    state.set_recent_store(recent);
    let result = match crate::navigation::load_remote_document_guarded_with(
        &crate::navigation::NavigationRequest::get(raw_url.as_str()),
        state.load_options(),
        &mut |_| true,
    ) {
        crate::navigation::LoadOutcome::Loaded(result) => *result,
        crate::navigation::LoadOutcome::Refused => Err("navigation refused".into()),
    };
    let address = state.address_input.clone();
    state.land_load(
        result,
        "load failed",
        &address,
        super::lifecycle::Landing::Replace,
    );
    state
}

#[cfg(test)]
mod start_page_tests {
    use super::*;

    fn entry(url: &str, title: &str) -> RecentEntry {
        RecentEntry {
            url: url.into(),
            title: title.into(),
        }
    }

    #[test]
    fn a_first_run_has_no_recent_list() {
        let (html, _) = start_page(&[]);
        assert!(html.contains("Agent Browser"));
        assert!(html.contains("Let an agent drive"));
        assert!(!html.contains("Recent"));
    }

    #[test]
    fn recent_rows_are_escaped_cut_and_capped() {
        let mut recent = vec![
            entry("https://example.com/", "Example <Domain>"),
            entry("https://ko.wikipedia.org/wiki/%EC%9C%84%ED%82%A4", ""),
            entry("https://a.test/?q=\"x\"", &"long ".repeat(20)),
        ];
        for i in 0..10 {
            recent.push(entry(&format!("https://n{i}.test/"), "n"));
        }
        let (html, _) = start_page(&recent);
        assert!(html.contains(r#"<span class="url">example.com</span>"#));
        assert!(html.contains("Example &lt;Domain&gt;"));
        assert!(html.contains("ko.wikipedia.org/wiki/위키"));
        assert!(html.contains(r#"<span class="name">ko.wikipedia.org</span>"#));
        assert!(html.contains(r#"href="https://a.test/?q=&quot;x&quot;""#));
        assert!(html.contains("long long long long long lo…"));
        assert_eq!(html.matches(r#"class="row""#).count(), START_RECENT);
    }

    #[test]
    fn display_urls_keep_escapes_that_are_not_text() {
        assert_eq!(display_url("http://h:8765/a%20b"), "h:8765/a b");
        assert_eq!(display_url("http://h/%0A"), "h/%0A");
        assert_eq!(display_url("http://h/%FF"), "h/%FF");
        assert_eq!(display_url("http://h/%zz%"), "h/%zz%");
    }
}
