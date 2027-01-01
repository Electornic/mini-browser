// Navigation lifecycle for BrowserState. Owns the per-document loading
// pipeline: URL/form/link/refresh dispatch, the async worker channel
// that drives the blocking fetch, and the commit funnel that lands a
// loaded (or failed) document on the visible page. History pushes live
// in `state/history.rs`; this module hands off to it via
// `commit_navigation` / `restore_entry`.

use std::sync::mpsc;

use crate::dom::NodeId;
use crate::{
    async_runtime,
    navigation::{LoadOutcome, LoadedDocument, NavigationRequest},
    net,
};

use super::frames::{Destination, FrameNavigation};
use super::new_tabs::{Load, TabRequest};
use super::policy::{ApproveMode, GatedKind, HopGuard, PolicyDecision};
use super::secret_params::secrets_of;
use super::typed_address::with_scheme;
use super::{
    BrowserState, HistoryEntry, MovedBy, PendingKind, PendingNavigation, build_form_submit_url,
    collect_form_data, encode_form_body,
};

/// Where [`BrowserState::land_load`] puts the page: a new history entry
/// (navigation) or in place of the current one (refresh, the first page).
pub(super) enum Landing {
    Push,
    Replace,
}

// The code of a `javascript:` link that is there only to go nowhere: `void(0)`,
// `;`, `{}`, `return false` …
fn does_nothing(code: &str) -> bool {
    let code = code
        .replace("%20", " ")
        .replace("%28", "(")
        .replace("%29", ")")
        .replace("%3B", ";");
    code.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
        .all(|word| {
            word.chars().all(|c| c.is_ascii_digit())
                || matches!(
                    word,
                    "void" | "null" | "undefined" | "true" | "false" | "return"
                )
        })
}

impl BrowserState {
    pub(super) fn navigate(&mut self) {
        if self.is_embedded() {
            // No address bar: a frame goes places through the page's gate.
            return;
        }
        let target = self.address_input.trim().to_string();
        if target.is_empty() {
            self.show_error_page("enter url", "enter url then press enter");
            return;
        }
        let target = with_scheme(&target);

        // Unparseable input falls through to the loader, which turns it
        // into the usual error page; there's nothing to gate.
        let request = NavigationRequest::get(target.clone());
        let url = net::Url::parse(&target);
        if self.pending_navigation.is_some() {
            // Another load is already in flight — drop the new request
            // (first-click-owns), same rationale as `reload_current`.
            if let Ok(url) = url {
                self.drop_lost(GatedKind::Navigate, url, &request);
            }
            return;
        }

        // (After whatever the page is up to.)
        self.order = u64::MAX;
        if let Ok(url) = url
            && !self.gate(GatedKind::Navigate, &url, &request, "load failed", None)
        {
            return;
        }

        // The bar shows where it goes, as after a click on a link.
        self.address_input = target;
        self.spawn_navigation(request, "load failed");
    }

    // Synthesise a `submit` event on `form_id` and, if no handler
    // calls `preventDefault()`, run the form's default action: a GET
    // navigation to `action` with the URL-encoded form data appended
    // as a query string. POST is intentionally not wired yet — once
    // the network goal lands (#15-17 in the Notion plan) it can route
    // through here too. Empty action falls back to the current URL so
    // self-submitting forms (`<form>` with no action attribute) work.
    /// `target`: where it goes, for `form.submit()` and `requestSubmit()`
    /// (compat round 7 1a — the first fires no `submit`, the second fired it
    /// inside the call). `None` (a click / implicit submission): `submit`
    /// fires first, and its handlers may still say where.
    pub(super) fn try_submit_form(
        &mut self,
        form_id: NodeId,
        submitter: Option<NodeId>,
        target: Option<String>,
    ) {
        let target = match target {
            Some(target) => target,
            None => {
                // (What its handlers do with windows at once is the person's if
                // the submission is.)
                let was = self.js.is_person_input();
                self.js.set_person_input(was || !self.input_from_agent);
                let stopped = self.js.dispatch_event(form_id, "submit");
                self.js.set_person_input(was);
                self.act_on_windows(was);
                if stopped {
                    return;
                }
                let target = self.target_of(form_id, submitter);
                self.opening = self.js.opening(form_id, &target, self.opening.clone());
                target
            }
        };
        self.opening.form = Some((self.document_generation(), form_id));

        // Read form attributes + data under a short borrow so the
        // navigation path below (which may rebuild the JS runtime)
        // doesn't overlap with our read.
        let (action, method, data) = {
            let document = self.parsed_document.borrow();
            let Some(elem) = document.element_data(form_id) else {
                return;
            };
            // The submitter's `formaction` / `formmethod` win.
            let from_submitter = |name: &str| {
                submitter
                    .and_then(|s| document.element_data(s))
                    .and_then(|e| e.attributes.get(name).cloned())
            };
            let action = from_submitter("formaction")
                .or_else(|| elem.attributes.get("action").cloned())
                .unwrap_or_default();
            let method = from_submitter("formmethod")
                .or_else(|| elem.attributes.get("method").cloned())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_else(|| "get".to_string());
            let data = collect_form_data(&document, form_id, submitter);
            // (A server may answer a POST with an address that has them.)
            let secrets = secrets_of(&document);
            let sent = data.iter().filter(|(_, value)| secrets.contains(value));
            let sent = sent.map(|(name, value)| (name.as_str(), value.as_str()));
            self.session.secret_params().add(sent);
            (action, method, data)
        };

        // HTML only knows get / post / dialog; anything else is GET.
        // `dialog` closes a <dialog>, which the toy doesn't model.
        let method = match method.trim() {
            "post" => "post",
            "dialog" => {
                page_log!("[form] method=dialog not supported, skipping submit");
                return;
            }
            _ => "get",
        };

        // Empty action means "self-post"; fall back to the current
        // URL so a query-string-only update still navigates somewhere.
        let target_action = if action.is_empty() {
            match self.current_url.as_ref() {
                Some(url) => url.to_string(),
                None => {
                    page_log!("[form] empty action and no current url, skipping submit");
                    return;
                }
            }
        } else {
            action
        };

        if method == "post" {
            self.submit_post(&target_action, encode_form_body(&data), &target);
            return;
        }
        // (`javascript:` takes no query.)
        let scheme = target_action.trim_start().get(..11);
        let submit_url = if scheme.is_some_and(|s| s.eq_ignore_ascii_case("javascript:")) {
            target_action
        } else {
            build_form_submit_url(&target_action, &data)
        };
        self.navigate_in(&submit_url, &target);
    }

    // A page's script may have put a password in the address by itself.
    fn note_secrets_in(&self, url: &net::Url) {
        if url.path.contains('=') {
            let secrets = secrets_of(&self.parsed_document.borrow());
            let params = self.session.secret_params();
            params.add_from(&url.path, &secrets);
        }
    }

    fn submit_post(&mut self, action: &str, body: String, target: &str) {
        let Some(url) = self.resolve_or_report(action, "form failed") else {
            return;
        };
        let request = NavigationRequest::form_post(url.to_string(), body);
        let to = self.destination(target);
        self.start_navigation(to, GatedKind::Submit, url, request, "form failed");
    }

    /// Follow `href` into the document `target` names (`frames/navigate.rs`).
    pub(super) fn navigate_in(&mut self, href: &str, target: &str) {
        let Some(url) = self.resolve_or_report(href, "link failed") else {
            return;
        };
        self.note_secrets_in(&url);
        let request = NavigationRequest::get(url.to_string());
        let to = self.destination(target);
        self.start_navigation(to, GatedKind::Navigate, url, request, "link failed");
    }

    pub(super) fn resolve_or_report(
        &mut self,
        href: &str,
        error_title: &'static str,
    ) -> Option<net::Url> {
        match self.resolve_href(href) {
            Ok(url) => Some(url),
            Err(error) => {
                page_log!("{error}");
                // As in a browser the page stays, and with it whatever else
                // it is up to.
                self.tell_unopened(error_title, href);
                None
            }
        }
    }

    // `href` doesn't open here: `tel:`, an app's scheme, a wrong address.
    fn tell_unopened(&mut self, error_title: &'static str, href: &str) {
        // (Only the scheme is told: the rest may hold what was typed.)
        let (scheme, rest) = match href.split_once(':') {
            Some((scheme, rest)) => (Some(scheme.trim().to_ascii_lowercase()), rest),
            None => (None, href),
        };
        let what = match scheme.as_deref() {
            // `javascript:void(0)`: a button, whose handler did its work.
            Some("javascript") if does_nothing(rest) => return,
            Some(scheme)
                if scheme.len() < 40
                    && !matches!(scheme, "http" | "https")
                    && !scheme.contains(['/', '?', '#']) =>
            {
                format!("`{scheme}:` addresses don't open here")
            }
            _ => "not a valid address".into(),
        };
        self.hear_unopened(vec![(error_title, what)]);
    }

    /// Links that didn't open, of this document or a frame of it: the page
    /// tells the agent and the person.
    pub(super) fn hear_unopened(&mut self, links: Vec<(&'static str, String)>) {
        if self.is_embedded() {
            self.unopened.extend(links);
            return;
        }
        for (error_title, what) in links {
            self.js
                .report_console_error(format!("{error_title}: {what}"));
            // (`loading…` and what wasn't sent matter more.)
            if self.pending_navigation.is_none() && !self.status_text.starts_with(super::NOT_SENT) {
                self.set_status(error_title, crate::palette::Tone::Stop);
            }
        }
    }

    /// Whether what the agent (or a script: `from_agent`) starts now can
    /// become a question. If not, nothing has to wait for one.
    pub(super) fn may_ask(&self, from_agent: bool) -> bool {
        self.can_ask && from_agent && self.session.agent_policy().approve == ApproveMode::Ask
    }

    fn would_pass(&self, kind: GatedKind, url: &net::Url, request: &NavigationRequest) -> bool {
        let action = super::policy::GatedAction {
            kind,
            method: request.method.clone(),
            target: url.clone(),
        };
        let mut policy = self.session.agent_policy().clone();
        let site = self.site_left();
        let decision =
            super::policy::decide(&mut policy, self.input_from_agent, site.as_ref(), &action);
        matches!(decision, PolicyDecision::Allowed | PolicyDecision::Approved)
    }

    fn start_navigation(
        &mut self,
        to: Destination,
        kind: GatedKind,
        url: net::Url,
        request: NavigationRequest,
        error_title: &'static str,
    ) {
        // First-click-owns: a click on a link while a previous navigation is
        // still loading is dropped. The address bar stays where the in-flight
        // load put it.
        let form = self.opening.form;
        let waiting = self.waiting_form.as_ref();
        let leaves = self.pending_navigation.is_some()
            || waiting.is_some_and(|waiting| waiting.opening.form != form);
        let apart = matches!(to, Destination::Tab(_));
        if leaves && !apart {
            self.drop_lost(kind, url, &request);
            return;
        }
        if let Destination::Tab(name) = &to
            && !self.is_embedded()
        {
            let load = Load {
                kind,
                url,
                request,
                error_title,
                form,
                from_agent: None,
                approved: false,
                handed: false,
            };
            self.send_to_tab(name, load);
            return;
        }
        // (In a frame, one for a tab may find none.)
        let sure = !matches!(to, Destination::Tab(_) | Destination::Named(_));
        if sure || self.opening.allowed {
            self.take_back_submission();
        }
        // (With nothing to ask, the first one goes: no need to tell apart
        // what isn't for the page.)
        let asks = self.may_ask(self.input_from_agent);
        let here = match to {
            Destination::Here => true,
            Destination::Hidden | Destination::NewTab => !asks,
            _ => false,
        };
        let here = here && !self.is_embedded();
        // (Of those it asks about, the gate tells which one counts.)
        // (One the gate refuses keeps nothing else back.)
        let waits =
            here && self.opens_tabs && form.is_some() && self.would_pass(kind, &url, &request);
        if here && !waits {
            self.navigate_page(kind, url, request, error_title);
            return;
        }
        if !waits
            && to == Destination::Here
            && kind == GatedKind::Navigate
            && self.is_same_document_fragment(&url)
        {
            self.navigate_to_fragment(url);
            return;
        }
        let navigation = FrameNavigation {
            to: if waits { Destination::Here } else { to },
            kind,
            url,
            request,
            error_title,
            from_agent: self.input_from_agent,
            order: self.order,
            document: self.document_generation,
            opening: self.opening.clone(),
        };
        if waits {
            self.waiting_form = Some(navigation);
        } else {
            self.frame_navigations.push(navigation);
        }
    }

    /// The page itself goes to `request`, past the policy gate.
    pub(super) fn navigate_page(
        &mut self,
        kind: GatedKind,
        resolved: net::Url,
        request: NavigationRequest,
        error_title: &'static str,
    ) {
        if self.pending_navigation.is_some() {
            self.drop_lost(kind, resolved, &request);
            return;
        }
        if !self.gate(kind, &resolved, &request, error_title, None) {
            return;
        }

        if kind == GatedKind::Navigate && self.is_same_document_fragment(&resolved) {
            self.navigate_to_fragment(resolved);
            return;
        }

        // Sync UI feedback (URL bar shows the click target, focus moves
        // off the bar) lands the same frame as the click. The actual
        // load runs on the worker thread and commits later via
        // `poll_pending_navigation`.
        self.address_input = resolved.to_string();
        self.address_bar_selected = false;
        self.address_bar_focused = false;
        self.spawn_navigation(request, error_title);
    }

    /// A link to `#fragment` of the document already shown (same URL up to
    /// the fragment) is a same-document navigation: browsers don't reload,
    /// they add a history entry and fire `hashchange` — what hash routers
    /// are built on.
    pub(super) fn is_same_document_fragment(&self, target: &net::Url) -> bool {
        let Some(current) = &self.current_url else {
            return false;
        };
        let (target, current) = (target.to_string(), current.to_string());
        let without_fragment = |href: &str| href.split('#').next().unwrap_or("").to_string();
        target.contains('#') && without_fragment(&target) == without_fragment(&current)
    }

    /// Mirror the page's `location` into `current_url` (the address bar and
    /// the agent's trusted `url:` line) after `pushState` / `replaceState`.
    /// The JS side only accepts same-origin URLs; the origin check here is
    /// a second line so the trusted URL can never move to another site.
    /// Whether it moved.
    pub(super) fn sync_url_from_js(&mut self) -> bool {
        let href = self.js.location_href();
        let Some(current) = &self.current_url else {
            return false;
        };
        if href.is_empty() || href == current.to_string() {
            return false;
        }
        let Ok(next) = net::Url::parse(&href) else {
            return false;
        };
        if (&next.scheme, &next.host, next.port) != (&current.scheme, &current.host, current.port) {
            return false;
        }
        if !self.address_bar_focused {
            self.address_input = next.to_string();
        }
        self.note_secrets_in(&next);
        self.current_url = Some(next);
        true
    }

    pub(super) fn spawn_navigation(
        &mut self,
        request: NavigationRequest,
        error_title: &'static str,
    ) {
        let guard = self.hop_guard();
        self.spawn_guarded(request, error_title, guard);
    }

    pub(super) fn spawn_guarded(
        &mut self,
        request: NavigationRequest,
        error_title: &'static str,
        guard: HopGuard,
    ) {
        // Caller already established `pending_navigation.is_none()` and
        // resolved the target string. The worker owns the blocking
        // `load_remote_document` call; the receiver lands on
        // `pending_navigation` and `poll_pending_navigation` drains it
        // on a later frame.
        // (It comes after what a script did to empty this window.)
        let own = self.window;
        self.tab_requests.retain(|request| {
            !matches!(request, TabRequest::Go { window, load: None, .. } if *window == own)
        });
        // (An empty tab is not left for want of what another page was to send.)
        self.windows().set_awaits(own, true);
        self.sent_by = self.sender();
        self.note_hand();
        let (sender, receiver) = mpsc::channel();
        let wake = self.session.wake().clone();
        let options = self.load_options();
        let going = request.clone();
        async_runtime::handle().spawn_blocking(move || {
            let _ = sender.send(run_guarded_load(&request, options, guard));
            // Poke the shell's `EventLoopProxy` so the next frame fires
            // immediately. Without this the main thread would have to
            // poll `pending_navigation.is_some()` via
            // `wants_continuous_redraw` and stay at 60 fps until the
            // worker landed — which it used to do.
            wake.ring();
        });
        self.pending_navigation = Some(PendingNavigation {
            kind: PendingKind::Navigate { error_title },
            request: going,
            bar: self.address_input.clone(),
            receiver,
            came: None,
            by_hand: self.is_by_hand(),
            unsaid: false,
        });
        self.set_status("loading…", crate::palette::Tone::Muted);
    }

    pub(super) fn is_by_hand(&self) -> bool {
        self.owner == super::TabOwner::Agent && !self.input_from_agent
    }

    // Who sends this page on, as it does so itself.
    fn sender(&self) -> MovedBy {
        match self.is_hidden() {
            true => MovedBy::Script,
            false => MovedBy::Person,
        }
    }

    /// A call did something to this page, and is over or sent it somewhere just
    /// now: what it waits for came of that. `there`: so did where it is.
    pub fn note_call(&mut self, there: bool) {
        if let Some(pending) = &self.pending_navigation {
            if !pending.by_hand && !pending.unsaid && !self.handed {
                self.sent_by = MovedBy::Call;
            }
        } else if there && self.moved_by == MovedBy::Script {
            self.moved_by = MovedBy::Call;
        }
    }

    /// A call has to do with this page from now on: where a script has sent it
    /// before did not come of that.
    pub fn note_sent_before(&mut self) {
        if let Some(pending) = &mut self.pending_navigation {
            pending.unsaid = self.sent_by == MovedBy::Script;
        }
    }

    /// The person sent it where it is on its way to, as far as is known.
    pub fn is_sent_by_person(&self) -> bool {
        self.pending_navigation.is_some() && self.sent_by == MovedBy::Person
    }

    /// This page goes elsewhere, or opens a tab. Is that the person's doing, in
    /// an agent's page?
    pub(super) fn note_hand(&mut self) {
        self.by_hand |= self.is_by_hand();
    }

    pub(super) fn set_status(&mut self, text: impl Into<String>, color: crate::palette::Tone) {
        self.status_text = text.into();
        self.status_color = color;
    }

    pub(super) fn show_error_page(&mut self, title: &str, message: &str) {
        self.restore_entry(self.error_entry(title, message, &self.address_input));
    }

    pub(super) fn resolve_href(&self, href: &str) -> Result<net::Url, String> {
        if href.contains("://") {
            net::Url::parse(href).map_err(|error| format!("url error: {error:?}"))
        } else if let Some(base_url) = &self.current_url {
            base_url
                .resolve(href)
                .map_err(|error| format!("url error: {error:?}"))
        } else {
            Err("relative link requires a loaded base url".into())
        }
    }

    pub(super) fn reload_current(&mut self) {
        // Refresh refetches the current document in place. Unlike navigate(), it does not
        // touch the back/forward stacks — the user expects "reload" to land on the same
        // page they were already viewing.
        if self.pending_navigation.is_some() {
            // A previous refresh is still in flight — let it finish.
            // Last-wins coalescing would force-cancel the worker, but
            // ureq has no cancellation token, so the simpler rule is
            // "first click owns the slot until the worker reports back".
            return;
        }

        let Some(url) = self.current_url.clone() else {
            self.set_status("nothing to refresh", crate::palette::Tone::Faint);
            return;
        };

        self.sent_by = self.sender();
        self.note_hand();
        let (sender, receiver) = mpsc::channel();
        let request = NavigationRequest::get(url.to_string());
        let going = request.clone();
        let wake = self.session.wake().clone();
        let guard = self.hop_guard();
        let options = self.load_options();
        async_runtime::handle().spawn_blocking(move || {
            // The worker thread owns the blocking `load_remote_document` call.
            // Send may fail if the BrowserState was dropped while the load
            // was in flight (e.g. window close mid-fetch); ignore that case.
            let _ = sender.send(run_guarded_load(&request, options, guard));
            // Wake the main thread so the next frame fires immediately;
            // same rationale as `spawn_navigation`.
            wake.ring();
        });
        self.pending_navigation = Some(PendingNavigation {
            kind: PendingKind::Refresh,
            request: going,
            bar: self.address_input.clone(),
            receiver,
            came: None,
            by_hand: self.is_by_hand(),
            unsaid: false,
        });
        self.set_status("loading…", crate::palette::Tone::Muted);
    }

    // Drain at most one completed result from the worker channel. Called at
    // the top of every `display_list()` so that a finished load lands before
    // the frame's input dispatch sees stale `current_url` / status. The
    // `Disconnected` arm protects against a worker thread that panicked
    // inside the spawn_blocking closure: the slot clears and the user gets
    // an error page rather than a permanently stuck "loading…" indicator.
    pub(super) fn poll_pending_navigation(&mut self) {
        let Some(pending) = self.pending_navigation.as_mut() else {
            return;
        };
        let address = pending.request.url.clone();
        // What a person typed since: a load that fails leaves it in the bar.
        // (A script changes the bar to the page's own address.)
        let own = self.current_url.as_ref().map(|url| url.to_string());
        let typed = Some(self.address_input.clone())
            .filter(|bar| *bar != pending.bar && Some(bar) != own.as_ref());
        let composing = self.address_composing;
        let came = pending.came.take().map(Ok);
        let result = match came.unwrap_or_else(|| pending.receiver.try_recv()) {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.pending_navigation = None;
                let error = Err("worker disconnected".into());
                self.land_load(error, "refresh failed", &address, Landing::Replace);
                match typed {
                    Some(typed) => self.put_back_typed(typed, composing),
                    None => self.address_input = address,
                }
                return;
            }
        };
        let (kind, by_hand, unsaid) = (pending.kind, pending.by_hand, pending.unsaid);
        self.pending_navigation = None;
        let handed = std::mem::take(&mut self.handed);
        self.turned_away = false;
        // Redirect-hop decisions made on the worker join the session's
        // record; refusals also join its memory.
        for event in result.hop_events.into_iter().filter(|_| !handed) {
            if matches!(event.decision, PolicyDecision::Denied { .. }) {
                let mut policy = self.session.agent_policy();
                policy.record_rule_refusal(&event.action);
            }
            self.note_event(event);
        }
        let result = match result.outcome {
            LoadOutcome::Loaded(result) => *result,
            // A refused hop leaves the page exactly as it was: no error
            // page, no history entry.
            LoadOutcome::Refused => {
                self.set_status("blocked by policy", crate::palette::Tone::Stop);
                self.turned_away = handed;
                // (A tab that was opened for it has nothing to show.)
                self.windows().set_awaits(self.window, false);
                self.leave_blank(self.window);
                return;
            }
        };
        let failed = result.is_err();
        self.moved_by = self.sent_by;
        self.came_unsaid = unsaid;
        self.untold = true;
        self.came_by_hand = by_hand || handed;
        self.touched = false;
        match kind {
            PendingKind::Refresh => self.commit_refresh(result, &address),
            PendingKind::Navigate { error_title } => {
                self.commit_navigate(result, error_title, &address)
            }
        }
        if let Some(typed) = typed.filter(|_| failed) {
            self.put_back_typed(typed, composing);
        }
    }

    // Snapshot of the gate for a navigation worker (see `HopGuard`).
    pub(super) fn hop_guard(&self) -> HopGuard {
        HopGuard {
            policy: self.session.agent_policy().clone(),
            from_agent: self.input_from_agent,
            origin_page: self.site_left(),
            approved: self.approved.clone(),
            events: Vec::new(),
        }
    }

    fn commit_navigate(
        &mut self,
        result: Result<LoadedDocument, String>,
        error_title: &'static str,
        address: &str,
    ) {
        // Both URL-bar Enter and link/form clicks land here. Successful
        // loads push to the back/forward stack; failed loads commit the
        // canned error page the same way so the user can `back` out of a
        // broken navigation.
        // (An empty tab is no page to go back to.)
        let landing = if self.blank {
            Landing::Replace
        } else {
            Landing::Push
        };
        self.land_load(result, error_title, address, landing);
    }

    fn commit_refresh(&mut self, result: Result<LoadedDocument, String>, address: &str) {
        self.land_load(result, "refresh failed", address, Landing::Replace);
    }

    /// The one funnel a loaded (or failed) document takes onto the page —
    /// in-window navigation, refresh and the shell's start URL
    /// (`boot::initial_state`) all come here, so the install (link sheets,
    /// language, favicon, status) can't drift apart again (compat round 7
    /// 0a: the start URL used to build the state from the joined
    /// `stylesheet` alone and dropped every `<link>` sheet). `address` is
    /// what was asked for.
    pub(super) fn land_load(
        &mut self,
        result: Result<LoadedDocument, String>,
        error_title: &str,
        address: &str,
        landing: Landing,
    ) {
        let mut deferred = crate::navigation::Deferred::default();
        let loaded_ok = result.is_ok();
        let (entry, favicon) = match result {
            Ok(loaded) => (
                HistoryEntry {
                    address_input: loaded.final_url.to_string(),
                    document_html: loaded.document_html,
                    stylesheet: loaded.stylesheet,
                    images: loaded.images,
                    font_data: loaded.font_data,
                    font_files: loaded.font_files,
                    external_scripts: loaded.external_scripts,
                    current_url: Some(loaded.final_url),
                    status_text: "loaded".into(),
                    status_color: crate::palette::Tone::Muted,
                    content_language: loaded.content_language,
                    link_sheets: loaded.link_sheets,
                    opener_policy: loaded.opener_policy,
                },
                {
                    deferred = loaded.deferred;
                    loaded.favicon
                },
            ),
            Err(error) => {
                page_log!("{error}");
                (self.error_entry(error_title, &error, address), None)
            }
        };
        // The deferred images are the new document's (`js/images.rs`).
        self.expected_images = deferred.images.iter().map(|u| u.to_string()).collect();
        match landing {
            Landing::Push => self.commit_navigation(entry),
            Landing::Replace => self.restore_entry(entry),
        }
        // Favicon is owned by `BrowserState` rather than `HistoryEntry`
        // for now — back/forward does not restore the icon. Set after the
        // commit so a push doesn't snapshot the new icon onto the
        // *previous* page's history record.
        self.favicon = favicon;
        // Images a progressive load left for now (compat round 7 4b).
        self.start_deferred_loads(deferred);
        if loaded_ok {
            self.record_visit();
        }
    }

    /// Records visits in `store` from now on (`None` stops). Only a
    /// person's window sets one (mb-shell) — the agent browser never does.
    pub fn set_recent_store(&mut self, store: Option<crate::recent::RecentStore>) {
        self.recent = store;
    }

    // The landed page into the recent list, under its `<title>` as the
    // scripts left it at landing (a title set later is not seen).
    fn record_visit(&mut self) {
        let Some(store) = &self.recent else { return };
        let Some(url) = &self.current_url else { return };
        let title = document_title(&self.parsed_document.borrow());
        store.record(&url.to_string(), &title);
    }

    /// Returns true while a navigation is awaiting its worker thread.
    /// Tests use this to drive the per-frame poll loop without poking
    /// the private channel directly.
    pub fn has_pending_navigation(&self) -> bool {
        self.pending_navigation.is_some()
    }
}

// The text of the first `<title>` in `<head>` (empty when none).
pub(super) fn document_title(document: &crate::dom::Document) -> String {
    let Some(head) = document.head() else {
        return String::new();
    };
    let Some(title) = document.get(head).and_then(|node| {
        node.children.iter().copied().find(|&child| {
            document
                .element_data(child)
                .is_some_and(|e| e.tag_name == "title")
        })
    }) else {
        return String::new();
    };
    let mut text = String::new();
    if let Some(node) = document.get(title) {
        for &child in &node.children {
            if let Some(t) = document.text(child) {
                text.push_str(t);
            }
        }
    }
    text
}

// Worker-side load: follow redirects hop by hop, asking the guard first.
fn run_guarded_load(
    request: &NavigationRequest,
    options: crate::navigation::LoadOptions,
    mut guard: HopGuard,
) -> super::WorkerResult {
    let outcome =
        crate::navigation::load_remote_document_guarded_with(request, options, &mut |hop| {
            match net::Url::parse(&hop.url) {
                Ok(url) => guard.allow(&hop.method, url),
                // Unparseable hop: let the loader report it as a load error.
                Err(_) => true,
            }
        });
    super::WorkerResult {
        outcome,
        hop_events: guard.events,
    }
}
