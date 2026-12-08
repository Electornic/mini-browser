use super::*;

fn sample_html() -> &'static str {
    // The default landing page mimics Chrome's new tab page so the browser has
    // something visually meaningful to show before any URL is entered.
    r#"
        <div id="ntp">
            <div class="logo">mini browser</div>
            <div class="search-pill">Search the web or type a URL</div>
            <div class="shortcuts">
                <a href="https://example.com" class="tile">example</a>
                <a href="https://www.rust-lang.org" class="tile">rust</a>
                <a href="https://news.ycombinator.com" class="tile">hn</a>
                <a href="https://github.com" class="tile">github</a>
            </div>
        </div>
    "#
}

fn sample_css() -> &'static str {
    // Centering relies on the layout engine's new margin: auto + text-align: center
    // support, and the rounded surfaces rely on border-radius being wired through
    // the renderer. Together they sketch a Chrome-NTP silhouette without leaving
    // the block layout regime.
    r#"
        #ntp {
            width: 720px;
            margin-left: auto;
            margin-right: auto;
            padding-top: 48px;
            padding-bottom: 60px;
            text-align: center;
            background-color: #ffffff;
        }
        .logo {
            font-size: 48px;
            color: #5f6368;
            margin-bottom: 28px;
        }
        .search-pill {
            width: 472px;
            height: 22px;
            padding-top: 14px;
            margin-left: auto;
            margin-right: auto;
            margin-bottom: 40px;
            background-color: #f1f3f4;
            border-radius: 22px;
            color: #80868b;
            font-size: 14px;
        }
        .shortcuts {
            width: 600px;
            margin-left: auto;
            margin-right: auto;
        }
        .tile {
            width: 96px;
            height: 16px;
            padding-top: 36px;
            padding-bottom: 12px;
            padding-left: 8px;
            padding-right: 8px;
            background-color: #f1f3f4;
            border-radius: 12px;
            margin-left: 12px;
            margin-right: 12px;
            color: #3c4043;
            font-size: 12px;
            text-decoration: none;
        }
        .tile:hover {
            background-color: #e8eaed;
        }
        .tile:active {
            background-color: #dadce0;
        }
    "#
}

/// mb-shell's first page: `argv[1]` as the start URL, else the new-tab page.
pub fn load_initial_state() -> BrowserState {
    initial_state_with(env::args().nth(1), true)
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
    let Some(raw_url) = start_url else {
        return BrowserState::new(
            // NTP starts with an empty address bar so the placeholder text shows in
            // muted gray rather than as a real URL the user appears to have typed.
            String::new(),
            sample_html().to_string(),
            sample_css().to_string(),
            HashMap::new(),
            Vec::new(),
            HashMap::new(),
            None,
            "",
        );
    };
    let mut state = BrowserState::new(
        raw_url.clone(),
        String::new(),
        String::new(),
        HashMap::new(),
        Vec::new(),
        HashMap::new(),
        None,
        "",
    );
    state.set_progressive_load(progressive);
    let result = match crate::navigation::load_remote_document_guarded_with(
        &crate::navigation::NavigationRequest::get(raw_url.as_str()),
        state.load_options(),
        &mut |_| true,
    ) {
        crate::navigation::LoadOutcome::Loaded(result) => *result,
        crate::navigation::LoadOutcome::Refused => Err("navigation refused".into()),
    };
    state.land_load(result, "load failed", super::lifecycle::Landing::Replace);
    state
}
