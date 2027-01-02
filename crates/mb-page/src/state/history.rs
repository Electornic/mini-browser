// History stack management for BrowserState. Each navigation pushes a
// `HistoryEntry` (a full snapshot of the visible document + its
// resources) onto the back stack so back/forward can restore instantly
// without refetching. The forward stack is cleared whenever the user
// commits a fresh navigation — the linear-history model says diverging
// from a back state drops every future state, matching real browsers.

use std::collections::HashMap;

use crate::navigation::{error_document, is_error_document};
use crate::resource;

use super::policy::{GatedAction, GatedKind, PolicyDecision, PolicyEvent, loggable};
use super::{BrowserState, HistoryEntry, MovedBy};

/// How many pages back, and as many forward, a tab remembers (as Chrome).
const MAX_PAGES: usize = 50;

/// How many of the nearest of those keep their decoded pictures, by far the
/// most of what a page holds. The others fetch theirs again.
const WITH_PICTURES: usize = 5;

impl HistoryEntry {
    fn let_go_of_pictures(&mut self) {
        let due = &mut self.due.images;
        self.images.retain(|key, image| {
            // (One that came from nowhere on the net stays.)
            let fetched = *key == image.url.to_string();
            if fetched {
                due.push(image.url.clone());
            }
            !fetched
        });
    }
}

/// `entry` is the nearest page of `pages` now.
pub(super) fn remember(pages: &mut Vec<HistoryEntry>, entry: HistoryEntry) {
    pages.push(entry);
    pages.drain(..pages.len().saturating_sub(MAX_PAGES));
    let without = pages.len().saturating_sub(WITH_PICTURES);
    for entry in &mut pages[..without] {
        entry.let_go_of_pictures();
    }
}

impl BrowserState {
    pub fn snapshot(&self) -> HistoryEntry {
        // History snapshots include the decoded image cache and pre-fetched
        // script bodies so back/forward feels immediate — no re-fetching
        // (but for the pictures of a page that is far back: `remember`).
        HistoryEntry {
            address_input: self.own_address(),
            document_html: self.document_html.clone(),
            stylesheet: self.base_stylesheet.clone(),
            link_sheets: self.link_sheets.clone(),
            images: self.images.clone(),
            font_data: self.font_data.clone(),
            font_files: self.font_files.clone(),
            external_scripts: self.external_scripts.clone(),
            content_language: self.content_language.clone(),
            current_url: self.current_url.clone(),
            status_text: self.page_status.0.clone(),
            status_color: self.page_status.1,
            opener_policy: self.opener_policy,
            favicon: self.favicon.clone(),
            due: self.still_due(),
        }
    }

    /// The page's own address: the bar has what was typed or pressed to leave
    /// it by now. An error page has no URL and goes by the one that failed; the
    /// start page has none at all.
    pub(super) fn own_address(&self) -> String {
        let url = self.current_url.as_ref().map(|url| url.to_string());
        url.or_else(|| self.failed_address.clone())
            .unwrap_or_default()
    }

    pub(super) fn restore_entry(&mut self, mut entry: HistoryEntry) {
        self.blank = entry.is_blank();
        self.address_input = entry.address_input;
        self.end_address_composition();
        // Not typed, for a load still on its way.
        if let Some(pending) = &mut self.pending_navigation {
            pending.bar = self.address_input.clone();
        }
        let failed = entry.current_url.is_none() && is_error_document(&entry.document_html);
        self.failed_address = failed.then(|| self.address_input.clone());
        // Set the URL before install_document so the new JsRuntime's
        // `location` accessors observe the restored page's URL on the
        // very first script execution rather than the stale previous
        // page (or empty buffer on the bootstrap path).
        if let Some(left) = std::mem::replace(&mut self.current_url, entry.current_url) {
            self.last_site = Some(left);
        }
        self.content_language = entry.content_language;
        self.opener_policy = entry.opener_policy;
        // Where the page's thread waits for its images, those a page further
        // back didn't keep come before its scripts run, as they did at first.
        if !self.progressive_load {
            let images = std::mem::take(&mut entry.due.images);
            let images = resource::parallel_fetch(&images, resource::load_image);
            let by_url = images.into_iter().map(|it| (it.url.to_string(), it));
            entry.images.extend(by_url);
        }
        // The images too: the new document's `<img>` requests settle
        // against them while its scripts run (`js/images.rs`).
        self.images = entry.images;
        self.expected_images = entry.due.images.iter().map(|u| u.to_string()).collect();
        // And the fonts: what a script reads of the first layout, or draws
        // on a canvas, is already in them.
        self.font_data = entry.font_data;
        self.font_files = entry.font_files;
        self.font_set = None;
        self.sync_fonts();
        // (Before its scripts: they may have something newer to say.)
        self.page_status = (entry.status_text.clone(), entry.status_color);
        self.status_text = entry.status_text;
        self.status_color = entry.status_color;
        self.install_document_with_links(
            entry.document_html,
            entry.stylesheet,
            entry.link_sheets,
            entry.external_scripts,
        );
        self.scroll_offset = 0.0;
        self.address_bar_selected = false;
        self.favicon = entry.favicon;
        // (Compat round 7 4b.)
        self.start_deferred_loads(entry.due);
    }

    pub fn commit_navigation(&mut self, entry: HistoryEntry) {
        let left = self.snapshot();
        remember(&mut self.back_stack, left);
        self.forward_stack.clear();
        self.restore_entry(entry);
    }

    // Back/forward walk the document's own same-document entries
    // (pushState, fragment links) first, like a browser's joint session
    // history; only past them do they swap documents.
    pub fn go_back(&mut self) {
        if self.js.traverse_history(-1) {
            self.note_moved();
            self.arrive_in_history();
            return;
        }
        if let Some(previous) = self.back_stack.pop() {
            if !self.may_return_to(&previous) {
                self.back_stack.push(previous);
                return;
            }
            self.came_by_hand = false;
            self.came_unsaid = false;
            self.note_moved();
            let left = self.snapshot();
            remember(&mut self.forward_stack, left);
            self.restore_entry(previous);
            self.take_address_bar();
        }
    }

    pub fn go_forward(&mut self) {
        if self.js.traverse_history(1) {
            self.note_moved();
            self.arrive_in_history();
            return;
        }
        if let Some(next) = self.forward_stack.pop() {
            if !self.may_return_to(&next) {
                self.forward_stack.push(next);
                return;
            }
            self.came_by_hand = false;
            self.came_unsaid = false;
            self.note_moved();
            let left = self.snapshot();
            remember(&mut self.back_stack, left);
            self.restore_entry(next);
            self.take_address_bar();
        }
    }

    /// Whether back or forward may bring `entry` in: the allowed sites hold for
    /// the agent here too, where the person took the page there or the site off
    /// the list. Its own approval isn't asked again for a page it came from.
    fn may_return_to(&mut self, entry: &HistoryEntry) -> bool {
        let Some(target) = entry.current_url.clone() else {
            return true;
        };
        if !self.input_from_agent || self.session.agent_policy().allows(&target) {
            return true;
        }
        let action = GatedAction {
            kind: GatedKind::Navigate,
            method: "GET".into(),
            target,
        };
        page_log!(
            "[policy] agent action blocked (not an allowed origin): {}",
            loggable(&action)
        );
        self.note_event(PolicyEvent {
            action,
            decision: PolicyDecision::Blocked,
        });
        false
    }

    // As `note_hand`, for one that is over at once.
    pub(super) fn note_moved(&mut self) {
        self.note_hand();
        if self.is_by_hand() {
            self.came_by_hand = true;
            self.came_unsaid = false;
            self.note_address(MovedBy::Person);
        }
    }

    /// `by` moved this document on, to another address in it. A script's is
    /// no news beside who brought the document, unless the agent was told.
    pub(super) fn note_address(&mut self, by: MovedBy) {
        if by == MovedBy::Person || !self.untold {
            self.moved_by = by;
        }
        self.untold = true;
    }

    /// Same-document back/forward, after `popstate`: mirror the URL, and
    /// when only the fragment changed move `:target` before `hashchange`
    /// tells — entries `pushState` made with the same fragment leave it
    /// (compat round 4 step 4b).
    fn arrive_in_history(&mut self) {
        let fragment = |url: &Option<crate::net::Url>| {
            url.as_ref()
                .map(|u| u.path.split_once('#').map(|(_, f)| f.to_string()))
        };
        let before = fragment(&self.current_url);
        self.sync_url_from_js();
        if let Some(url) = &self.current_url {
            self.address_input = url.to_string();
        }
        self.take_address_bar();
        if fragment(&self.current_url) != before {
            self.indicate_fragment();
        }
        self.js.arrive_in_history();
        // (Where its handlers moved on to.)
        self.sync_url_from_js();
    }

    /// The bar has the address of where back or forward went, not what was
    /// being typed or composed there: with the keys still in it, the next
    /// ones replace it.
    fn take_address_bar(&mut self) {
        self.end_address_composition();
        self.address_bar_selected = self.address_bar_focused;
        // Not typed, for a load still on its way.
        if let Some(pending) = &mut self.pending_navigation {
            pending.bar = self.address_input.clone();
        }
    }

    pub(super) fn can_go_back(&self) -> bool {
        !self.back_stack.is_empty() || self.js.can_traverse_history(-1)
    }

    pub(super) fn can_go_forward(&self) -> bool {
        !self.forward_stack.is_empty() || self.js.can_traverse_history(1)
    }

    /// An error page about `address`.
    pub(super) fn error_entry(&self, title: &str, message: &str, address: &str) -> HistoryEntry {
        let (document_html, stylesheet) =
            error_document(title, message, &self.session.hide_secrets(address.trim()));
        HistoryEntry {
            address_input: address.into(),
            document_html,
            stylesheet,
            images: HashMap::new(),
            font_data: Vec::new(),
            font_files: crate::fonts::FontFiles::default(),
            external_scripts: HashMap::new(),
            current_url: None,
            status_text: title.into(),
            status_color: crate::palette::Tone::Stop,
            content_language: None,
            link_sheets: HashMap::new(),
            opener_policy: Default::default(),
            favicon: None,
            due: Default::default(),
        }
    }
}
