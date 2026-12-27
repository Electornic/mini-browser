use super::*;
use mb_render::font_system::fonts_key;

impl BrowserState {
    // Painter's-algorithm assembly of the final command list:
    // page commands first, then link decorations, then the input caret —
    // all translated by the chrome height minus current scroll — and
    // finally the chrome strip painted last so it stays pinned on top
    // even as page content scrolls into the y < CHROME_HEIGHT band.
    //
    // Returned as a `FrameScene` (compat round 7 4a): the page part in
    // page-area coordinates with its offset (`page_y`), the chrome as the
    // overlay — a window moves the pixels it has when only `page_y` moved.
    pub(super) fn assemble_display_commands(
        &self,
        viewport_width: usize,
        document_view: &DocumentView,
        hovered_href: Option<&str>,
        hovered_action: Option<ChromeAction>,
    ) -> render::FrameScene {
        let tab_title = self
            .current_url
            .as_ref()
            .map(|url| url.host.as_str())
            .filter(|host| !host.is_empty())
            .unwrap_or("New tab");
        let translate_y = CHROME_HEIGHT - self.scroll_offset;
        let commands = self.page_commands(document_view, hovered_href);
        let is_https = self
            .current_url
            .as_ref()
            .is_some_and(|url| url.scheme.eq_ignore_ascii_case("https"));
        let strip = self.tab_strip.clone().map(|mut strip| {
            // (Whose it is only the tabs know.)
            let front = &mut strip.tabs[strip.front];
            let mark = front.mark;
            *front = crate::tab_strip::TabLabel {
                mark,
                ..self.tab_label()
            };
            strip
        });
        let overlay = chrome_commands(ChromeState {
            viewport_width,
            address_input: &self.address_input,
            status_text: &self.status_text,
            status_color: self.status_color,
            address_bar_focused: self.address_bar_focused,
            address_bar_selected: self.address_bar_selected,
            show_caret: self.show_caret(),
            can_go_back: self.can_go_back(),
            can_go_forward: self.can_go_forward(),
            hovered_action,
            tab_title,
            is_https,
            tab_favicon: self.favicon.as_ref(),
            strip: strip.as_ref(),
            extras: self.chrome_extras,
        });
        render::FrameScene {
            document: self.document_generation,
            page: commands,
            page_y: translate_y,
            page_top: CHROME_HEIGHT,
            chrome_len: overlay.len(),
            overlay,
        }
    }

    /// The page part of a frame, in page coordinates: what the view
    /// painted, scrolled, with its frames' documents laid in, then link
    /// decorations and the focused field's caret. (Also a frame's own page
    /// — `frames.rs`.)
    pub(super) fn page_commands(
        &self,
        document_view: &DocumentView,
        hovered_href: Option<&str>,
    ) -> Vec<render::DisplayCommand> {
        // `document_view` is shared behind `Rc` (the view cache hands out
        // refcount clones, so deep-cloning the whole struct would defeat the
        // cache). Only the page commands need an owned Vec because `translate`
        // mutates in place; links + layout_root stay borrowed. Element
        // scrolling is applied here, outside the cache (compat round 5 1c):
        // each `ScrollGroup` moves by its container's offset.
        let mut commands = view::apply_scroll(
            &document_view.commands,
            &self.frame_scroll(),
            &document_view.scrolls,
        );
        // So are canvas bitmaps: drawing on one isn't a document change.
        self.js.fill_canvas_bitmaps(&mut commands);
        // (Last: a frame's canvases are its own document's.)
        commands = self.with_frames(commands);
        let links = view::scrolled_links(
            &document_view.links,
            &document_view.scrolls,
            &document_view.clips,
            &self.frame_scroll(),
        );
        commands.extend(link_decoration_commands(&links, hovered_href));
        // Page input caret rides on top of the page's own painted commands
        // and any link decorations, but underneath the chrome strip — same
        // z-order story as link underlines.
        let focused_node_id = self.focused_node_id();
        let (caret_dx, caret_dy) = focused_node_id.map_or((0.0, 0.0), |id| {
            self.frame_scroll().box_shift(&document_view.scrolls, id)
        });
        // The composition in progress, underlined (compat round 5 1e).
        if let Some(composition) = &self.composition
            && Some(composition.node) == focused_node_id
        {
            commands.extend(render::translate(
                view::composition_underline_commands(
                    &document_view.layout_root,
                    &document_view.transforms,
                    composition.node,
                    &composition.text,
                ),
                -caret_dx,
                -caret_dy,
            ));
        }
        commands.extend(render::translate(
            caret_commands_for_focused_input(
                &document_view.layout_root,
                &document_view.transforms,
                focused_node_id,
                self.caret_on(),
            ),
            -caret_dx,
            -caret_dy,
        ));
        commands
    }

    // Cache-aware wrapper around `view::build_document_view`. The
    // function returns a `DocumentView` either by cloning a previously
    // computed one (if every input that style/layout/paint depends on is
    // unchanged) or by rerunning the full pipeline and refreshing the
    // cache. The caller treats the returned value the same way regardless;
    // the savings come purely from skipping redundant work on idle frames.
    //
    // Cache key components:
    //   - `Document::revision()` covers every DOM mutation that flows
    //     through the arena's mutating methods or through the JS bridge's
    //     attribute setters (which now call `document.touch()` themselves).
    //   - `viewport_width` drives layout. The page height (window minus
    //     chrome) reaches style only through `@media`, so the key holds the
    //     block results (`media_results`) and `vh_height` instead of the
    //     height — see `CachedView`.
    //   - `hover` / `focus` / `focus_from_keyboard` / `active`
    //     snapshot the interaction state that style_tree_with_state
    //     cascades into the styled tree; a hover transition, a press or a
    //     focus move (or just its cause — `:focus-visible`) flips one of
    //     them and forces a rebuild on that frame only. Checked / disabled
    //     state is attributes, so a toggle bumps `revision` instead.
    //   - The installed fonts are one set for the process, so another
    //     browser's page can replace them between two frames: a view
    //     measured with others than are in now goes.
    //   - `current_url` and `images` change exclusively at install time, so
    //     `cached_view = None` in `install_document` covers them implicitly
    //     without a per-field comparison (`font_data` goes with the fonts).
    //   - The sheet list (`parsed_stylesheets`, round 5 3c2) changes at
    //     runtime only through the DOM: a `<style>` added, removed or
    //     edited, a `<link>` connected, its sheet becoming active
    //     (`JsRuntime::run_link_tasks` touches the document) or its
    //     attributes changing — all bump `revision`;
    //     `refresh_stylesheets` rebuilds it on that same miss.
    //
    // Render failures don't get cached — we want the next frame to retry
    // a fresh build (the failure may have been transient).
    pub(super) fn build_or_reuse_view(
        &mut self,
        viewport_width: usize,
        viewport_height: usize,
        active: bool,
    ) -> Rc<DocumentView> {
        let fonts = fonts_key();
        // Not even a part of it: a partial layout keeps the old widths.
        if self.cached_view.as_ref().is_some_and(|c| c.fonts != fonts) {
            self.cached_view = None;
        }
        let revision = self.parsed_document.borrow().revision();
        // `document.activeElement` (round 7 2e): `set_focus` pushes each
        // move; this catches focus set any other way (tests write
        // `focused_node`) and a focused element that left the document.
        self.js.set_focused_element(self.focused_node_id());
        let page_height = (viewport_height as f32 - CHROME_HEIGHT).max(0.0) as usize;
        let media = css::media::MediaContext::new(viewport_width as f32, page_height as f32);
        // What the height would key a view that read it: compared against
        // the cached view's own `vh_height` (0 when its style didn't).
        let vh_height_for = |view: &DocumentView| {
            if view.style_reads_viewport_height {
                page_height
            } else {
                0
            }
        };
        let (hovered, focused, keyboard) = (
            self.hovered_node,
            self.focused_node_id(),
            self.focus_from_keyboard,
        );
        // The key without the pointer: the viewport and the focus.
        let same_place = |cached: &CachedView, sheets: &[css::Stylesheet]| {
            cached.viewport_width == viewport_width
                && cached.focus == focused
                && cached.focus_from_keyboard == keyboard
                && cached.vh_height == vh_height_for(&cached.view)
                && (!cached.view.reads_viewport_height || cached.page_height == page_height)
                // Last: the only part that costs something (one comparison
                // per `@media` block), and only worth it when the rest
                // matched.
                && cached.media_results == media_bitset(sheets, &media)
        };
        let same_key = |cached: &CachedView, sheets: &[css::Stylesheet]| {
            cached.active == active && cached.hover == hovered && same_place(cached, sheets)
        };
        if let Some(cached) = self.cached_view.as_ref()
            && cached.revision == revision
            && same_key(cached, &self.parsed_stylesheets)
        {
            let view = Rc::clone(&cached.view);
            self.note_view(ViewPath::Reused, None, None);
            return view;
        }
        // Why this frame can't reuse the view (compat round 8 0a).
        let cause = match self.cached_view.as_ref() {
            None => MissCause::NoView,
            Some(cached) if cached.revision != revision => MissCause::Document,
            Some(cached)
                if cached.hover != hovered
                    || cached.focus != focused
                    || cached.focus_from_keyboard != keyboard
                    || cached.active != active =>
            {
                MissCause::Interaction
            }
            Some(_) => MissCause::Viewport,
        };
        // Only the pointer moved (or the press), over elements no rule
        // reads it on (compat round 8 1c — `hover_view.rs`): the view
        // stands. A window's fast path (D3).
        let unseen_pointer_move = cause == MissCause::Interaction
            && self.fast_paths()
            && self.cached_view.as_ref().is_some_and(|cached| {
                same_place(cached, &self.parsed_stylesheets)
                    && !self.hover_change_restyles(cached.hover, hovered)
            });
        if unseen_pointer_move && let Some(cached) = self.cached_view.as_mut() {
            cached.hover = hovered;
            cached.active = active;
            let view = Rc::clone(&cached.view);
            let check = self.incremental_check();
            self.note_view(ViewPath::Pointer, Some(cause), check);
            return view;
        }
        // The document changed and changed back since the cached view
        // (compat round 8 1b — a class flipped and flipped back), or only
        // `:target` moved and no rule reads it there (a link to a place in
        // the page, whose click lays it out to scroll): the view stands. A
        // window's fast path (D3).
        if self.fast_paths()
            && self.document_looks_the_same()
            && let Some(cached) = self.cached_view.as_mut()
            && same_key(cached, &self.parsed_stylesheets)
        {
            cached.revision = revision;
            let view = Rc::clone(&cached.view);
            self.parsed_document.borrow_mut().mark_changes();
            // A typed edit in between was put back too.
            self.value_edit = None;
            let check = self.incremental_check();
            self.note_view(ViewPath::Reverted, Some(cause), check);
            return view;
        }
        // Only a typed value changed (compat round 7 4e): repaint.
        if let Some(view) = self.repaint_value_edit(revision, viewport_width, page_height, same_key)
        {
            let check = self.incremental_check();
            self.note_view(ViewPath::ValueRepaint, Some(cause), check);
            return view;
        }
        // Same place, the document or the interaction moved (compat round
        // 8 4b — `view/partial.rs`): the old view, which only the cache
        // holds, is laid out again where the changes are. A window's fast
        // path (D3).
        // The style pass the cached view came from, for this one to start
        // from (compat round 8 3단계 — `style::restyle_tree`). A window's
        // fast path (D3).
        // Not kept where it can't pay: a document with shadow trees (the
        // pass always runs whole there), or for a few rebuilds after
        // several partial passes in a row ran whole.
        let kept = self
            .cached_view
            .as_mut()
            .and_then(|cached| cached.style.take());
        let mut resting = false;
        let keep = if !self.fast_paths() || self.parsed_document.borrow().has_shadow_roots() {
            view::StyleKeep::No
        } else if self.restyle_rest > 0 {
            self.restyle_rest -= 1;
            resting = true;
            view::StyleKeep::No
        } else {
            match kept {
                Some(kept) => view::StyleKeep::From(Box::new(kept)),
                None => view::StyleKeep::Start,
            }
        };
        let partial_from = (self.fast_paths()
            && self.cached_view.as_ref().is_some_and(|cached| {
                cached.viewport_width == viewport_width
                    && cached.page_height == page_height
                    && cached.vh_height == vh_height_for(&cached.view)
                    && Rc::strong_count(&cached.view) == 1
                    && Rc::weak_count(&cached.view) == 0
                    && cached.media_results == media_bitset(&self.parsed_stylesheets, &media)
            }))
        .then(|| self.cached_view.take())
        .flatten()
        .and_then(|cached| Rc::try_unwrap(cached.view).ok());
        let previous = self
            .view_diagnostics()
            .then(|| self.cached_view.as_ref().map(|c| Rc::clone(&c.view)))
            .flatten();
        if std::env::var_os("MB_VIEW_MISS").is_some() {
            page_log!(
                "[view-miss] {}",
                match self.cached_view.as_ref() {
                    None => "no view".to_string(),
                    Some(c) => format!(
                        "rev {}->{} hover {:?}->{:?} focus {:?}->{:?} active {}->{} width {}->{}",
                        c.revision,
                        revision,
                        c.hover,
                        self.hovered_node,
                        c.focus,
                        self.focused_node_id(),
                        c.active,
                        active,
                        c.viewport_width,
                        viewport_width
                    ),
                }
            );
        }
        // Cache miss: the DOM (revision), viewport, or interaction state
        // moved.
        // Wall clock for the `[mb-budget]` watchdog only — stderr, never
        // observations (the determinism exception in state/budget.rs).
        let started = std::time::Instant::now();
        let interaction = self.interaction_state(active);
        let mut partial = None;
        let mut let_go = None;
        let mut kept_style = None;
        let mut restyle = None;
        let mut previous = previous;
        let layout_result = match partial_from {
            Some(old) => self
                .update_view(
                    old,
                    keep,
                    revision,
                    viewport_width,
                    page_height,
                    interaction,
                )
                .map(|updated| {
                    // A whole build after all: the old view is what the
                    // diagnostics compare against.
                    let husk = Rc::new(updated.husk);
                    if !updated.layout.is_partial() && self.view_diagnostics() {
                        previous = Some(Rc::clone(&husk));
                    }
                    partial = Some(updated.layout);
                    let_go = Some(husk);
                    kept_style = updated.kept;
                    restyle = updated.restyle;
                    updated.view
                }),
            None => self
                .build_whole_view(revision, viewport_width, page_height, interaction, keep)
                .map(|(view, kept, how)| {
                    kept_style = kept;
                    restyle = how;
                    view
                }),
        };
        // A rebuild that kept nothing to rest still counts in the reports.
        if resting && restyle.is_none() {
            restyle = Some(style::Restyle::Whole(RESTING));
        }
        match restyle {
            Some(style::Restyle::Partial { .. }) => self.restyle_misses = 0,
            // Only whole passes the sheets call for: one a load or a state
            // change caused says nothing of the next.
            Some(whole) if whole.sheets_force_whole() => {
                self.restyle_misses += 1;
                if self.restyle_misses >= RESTYLE_MISSES_BEFORE_REST {
                    self.restyle_misses = 0;
                    self.restyle_rest = RESTYLE_REST;
                }
            }
            _ => {}
        }
        let media_results = media_bitset(&self.parsed_stylesheets, &media);
        let url = self.current_url.as_ref().map(|u| u.to_string());
        if let Some(line) =
            budget::report(started.elapsed(), budget::budget(), url.as_deref(), || {
                self.parsed_document.borrow().live_node_count()
            })
        {
            page_log!("{line}");
        }
        match layout_result {
            Ok(view) => {
                let shared = Rc::new(view);
                // A new layout: offsets clamped to the new ranges, gone
                // containers dropped; scripts get the new containers.
                self.element_scroll.reconcile(&shared.scrolls);
                self.scroll_boxes_dirty = true;
                // Refresh the layout-geometry map the JS bridge serves to
                // getBoundingClientRect / offset* / client*. Built only here
                // (on a real build, i.e. layout changed) and folded against
                // the current scroll so coordinates are content-viewport
                // relative. JS reads it next frame — the accepted one-frame
                // lag (SPA Tier 1 #6).
                let mut rects = HashMap::new();
                collect_layout_rects(
                    &shared.layout_root,
                    &shared.scrolls,
                    &shared.transforms,
                    &mut rects,
                );
                self.js.set_layout_rects(rects);
                self.js.set_layout_scroll(self.scroll_offset);
                let replaced = self.cached_view.replace(CachedView {
                    revision,
                    viewport_width,
                    media_results,
                    vh_height: vh_height_for(&shared),
                    page_height,
                    fonts,
                    hover: self.hovered_node,
                    focus: focused,
                    focus_from_keyboard: self.focus_from_keyboard,
                    active,
                    view: Rc::clone(&shared),
                    // Only a view made from the document as it is now
                    // (the log is marked just below).
                    style: kept_style
                        .filter(|_| self.parsed_document.borrow().revision() == revision),
                });
                // Let go of the old view after this frame is on screen
                // (compat round 8 1d) — what a partial layout left of it.
                self.retire_view(let_go.or(replaced.map(|cached| cached.view)));
                // Changes from here on are against this view (1b) — unless
                // the document moved while it was built (a sheet refresh
                // touching it): then the log stays as it is, opaque.
                let mut document = self.parsed_document.borrow_mut();
                let log_opaque = document.opaque_reason().map(ToString::to_string);
                if document.revision() == revision {
                    document.mark_changes();
                }
                drop(document);
                let changes = previous
                    .map(|before| view::style_changes(&before.layout_root, &shared.layout_root));
                // A whole layout from the last frame's view may have taken
                // boxes from it (the layout cache, compat round 9 2단계 C1).
                let check = (partial.is_some_and(view::PartialOutcome::is_partial)
                    || (partial.is_some() && layout::reuse::enabled())
                    || restyle.is_some_and(style::Restyle::is_partial))
                .then(|| self.incremental_check())
                .flatten();
                self.note_full_view(cause, shared.build_times, changes, partial, restyle, check);
                self.view_report.log_opaque = log_opaque;
                shared
            }
            Err(build_error) => {
                page_log!("{build_error}");
                self.note_view(ViewPath::Whole, Some(cause), None);
                self.set_status("render failed", crate::palette::Tone::Stop);
                // Tear down any stale cached view from before the failure
                // so a subsequent recovery rebuilds against current inputs.
                self.cached_view = None;
                Rc::new(DocumentView {
                    commands: Vec::new(),
                    links: Vec::new(),
                    // Empty fallback root so downstream hit-testing can run safely.
                    layout_root: layout::LayoutBox {
                        box_type: layout::BoxType::AnonymousBlock,
                        dimensions: layout::Dimensions::default(),
                        children: Vec::new(),
                    },
                    clips: layout::ClipTable::default(),
                    scrolls: layout::ScrollTable::default(),
                    transforms: view::TransformTable::default(),
                    reads_viewport_height: false,
                    style_reads_viewport_height: false,
                    document_height: 0.0,
                    build_times: view::BuildTimes::default(),
                    stretched_heights: Default::default(),
                    layout_records: Default::default(),
                    images_key: 0,
                })
            }
        }
    }

    // Refresh the document-order sheet list (`parsed_stylesheets`, compat
    // round 5 3c2) from the live DOM. Memoised on the document revision: a
    // hover/focus/viewport-only rebuild leaves the revision alone and
    // short-circuits here, so the tree walk only runs when the DOM actually
    // changed (the only thing that can add, remove, or edit a `<style>`, or
    // connect a link or activate its sheet); only new sources are parsed.
    // This is what makes JS-injected CSS (styled-components / emotion / MUI
    // / `el = createElement('style')`) apply on the very next frame.
    pub(super) fn refresh_stylesheets(&mut self, revision: u64) {
        if self.inline_style_revision == Some(revision) {
            return;
        }
        self.refresh_link_stylesheet();
        let changed = self.js.refresh_sheet_list(
            &mut self.sheet_list,
            &mut self.parsed_stylesheets,
            &self.base_stylesheet,
        );
        if changed {
            self.font_loads.sheets_changed();
        }
        self.inline_style_revision = Some(revision);
    }

    /// Recompose the external CSS text (`stylesheet`) from the per-link
    /// sheets when what decides it changed (compat round 5 3c —
    /// `js/links.rs`). Every such change moves the document revision, so
    /// this rides the sheet list's memo. Text only — the cascade reads the
    /// sheet list.
    pub(super) fn refresh_link_stylesheet(&mut self) {
        let key = self.js.link_sheet_key();
        if self.link_sheet_key.as_ref() == Some(&key) {
            return;
        }
        let linked = self.js.compose_link_sheets(&key);
        self.stylesheet = js::links::with_base(&self.base_stylesheet, &linked);
        self.link_sheet_key = Some(key);
    }

    /// Rewrite every active `<link>` sheet's text (the compat probe's
    /// `:defined` what-if; round 5 3c2 — the external CSS is no longer one
    /// sheet to replace). The next frame restyles.
    pub fn rewrite_link_sheets(&mut self, f: impl FnMut(&str) -> String) {
        self.js.rewrite_link_sheets(f);
    }

    /// Every active `<link>` sheet's URL and text, tree order. Unlike
    /// `link_sheets` this has the ones the page's scripts linked. For the
    /// compat probe.
    pub fn active_link_sheets(&self) -> Vec<(String, String)> {
        self.js.active_link_sheets()
    }

    /// Reports whether the browser has *time-driven* visual changes
    /// that need a follow-up frame even with no input: the caret blink
    /// (the address bar owns focus and isn't in select-all mode) or any
    /// live JS-side timer or `requestAnimationFrame` callback
    /// (`js.has_pending_work()`). Hover, click, scroll and keyboard
    /// changes are event-driven — the shell redraws on those anyway.
    /// In-flight navigations ride the wake hook instead (`Session`).
    ///
    /// A window should pace itself with `next_frame_delay`, which says
    /// *when*: spinning on this re-renders the page every frame while
    /// the caret blinks (idle CPU at 100%).
    pub fn wants_continuous_redraw(&self) -> bool {
        let caret_blinking = self.address_bar_focused && !self.address_bar_selected;
        caret_blinking || self.js.has_pending_work()
    }

    /// The caret blink clock for the next frame, in ms on any steady clock
    /// (a window's time since it opened). Without it frames blink by frame
    /// count — fine at 60 fps, wrong for a window that sleeps between
    /// frames. Applies to the next `display_list` only: an agent frame in
    /// between never sees it (its pixels stay independent of the wall
    /// clock).
    pub fn set_caret_clock(&mut self, now_ms: u64) {
        self.caret_clock = Some(now_ms);
    }

    /// How long a window may sleep before the next frame with no input,
    /// `None` = until input (or a navigation wake): the next caret toggle
    /// (at `now_ms` on the `set_caret_clock` clock), the next JS timer
    /// deadline (engine clock), or now for a `requestAnimationFrame`
    /// callback (the window paces those to its frame rate). Read after a
    /// frame.
    pub fn next_frame_delay(&self, now_ms: u64) -> Option<std::time::Duration> {
        use std::time::Duration;
        let mut next: Option<Duration> = None;
        let mut sooner = |delay: Duration| next = Some(next.map_or(delay, |n| n.min(delay)));
        // +1 ms: a wake-up a hair early (ms rounding) would find the
        // toggle or timer not yet due and need a second frame.
        if self.caret_blinking() {
            sooner(Duration::from_millis(
                CARET_BLINK_MS - now_ms % CARET_BLINK_MS + 1,
            ));
        }
        if self.js.has_animation_frame_callbacks()
            || self.js.has_microtasks_left()
            || self.js.has_pending_resize_observations()
            || self.frames.repaint
            || self.place_is_due()
            || self.needs_fonts()
        {
            sooner(Duration::ZERO);
        }
        if let Some(delay) = self.hover_wake(now_ms) {
            sooner(delay);
        }
        // Deferred images (4b) wake the window through the navigation
        // hook; without one, look again soon.
        // So do downloads a page's scripts started (`js/wake.rs`).
        // So do frames' documents (`frames.rs`) and added fonts (`fonts.rs`).
        if self.waits_for_downloads() && !self.session.wake().is_set() {
            sooner(Duration::from_millis(16));
        }
        if let Some(deadline) = self.js.next_timer_deadline() {
            let now = self.js.clock_now_ms();
            sooner(if deadline <= now {
                Duration::ZERO
            } else {
                Duration::from_millis(deadline - now + 1)
            });
        }
        next
    }

    /// A navigation, or something the page or a script of it asked for, is on
    /// its way; or its `load` waits for one.
    pub fn is_loading(&self) -> bool {
        self.pending_navigation.is_some() || self.waits_for_downloads() || self.load_event_pending
    }

    /// Something the page asked for is on its way: the wake hook rings when
    /// it is in.
    pub(super) fn waits_for_downloads(&self) -> bool {
        self.pending_images.is_some()
            || self.js.has_downloads()
            || self.frames.loading()
            || self.font_loads.loading()
    }

    /// A caret is on screen and blinking: the address bar's, or a focused
    /// page text field's (the caret `assemble_display_commands` paints).
    fn caret_blinking(&self) -> bool {
        if self.address_bar_focused {
            return !self.address_bar_selected;
        }
        let Some(id) = self.focused_node_id() else {
            return false;
        };
        if let Some(page) = self.frame_page(id) {
            return page.caret_blinking();
        }
        self.cached_view.as_ref().is_some_and(|cached| {
            view::field_caret_rect(&cached.view.layout_root, &cached.view.transforms, id).is_some()
        })
    }

    /// The blink phase this frame paints: by the window's caret clock when
    /// it set one, else 30 frames on / 30 off.
    pub(super) fn caret_on(&self) -> bool {
        match self.frame_caret_clock {
            Some(ms) => (ms / CARET_BLINK_MS).is_multiple_of(2),
            None => (self.frame_index / 30).is_multiple_of(2),
        }
    }

    /// The hook `set_navigation_wake` installed (for a browser that takes
    /// this one's place in its window).
    pub fn navigation_wake(&self) -> Option<Arc<dyn Fn() + Send + Sync>> {
        self.session.wake().get()
    }

    /// [`Session::set_wake`], for a browser of one page.
    pub fn set_navigation_wake(&mut self, hook: Arc<dyn Fn() + Send + Sync>) {
        self.session.set_wake(hook);
    }
}

/// The document's `@media` block results, packed (the view cache key).
fn media_bitset(sheets: &[css::Stylesheet], media: &css::media::MediaContext) -> Vec<u64> {
    css::media::media_bitset(sheets.iter().map(|sheet| sheet.media.as_slice()), media)
}

// Walk the laid-out box tree and record each element's geometry into a
// `NodeId -> ElementRect` map for the JS bridge (getBoundingClientRect &
// co.). Anonymous boxes carry no NodeId and are skipped (their children are
// still visited). `scroll` is the current page scroll, subtracted from `y`
// so the rects are content-viewport relative rather than document absolute.
// Rects are border-box for x/y/width/height and padding-box for client_*.
fn collect_layout_rects(
    layout_box: &layout::LayoutBox,
    scrolls: &layout::ScrollTable,
    transforms: &view::TransformTable,
    out: &mut HashMap<NodeId, js::ElementRect>,
) {
    let node = match &layout_box.box_type {
        layout::BoxType::BlockNode(n)
        | layout::BoxType::FlexNode(n)
        | layout::BoxType::GridNode(n)
        | layout::BoxType::TableNode(n) => Some(n),
        layout::BoxType::AnonymousBlock => None,
    };
    // A `::before`/`::after` box (compat round 5 4a) carries its host's
    // id but isn't the host's box — `getBoundingClientRect` leaves it out.
    if node.is_some_and(|n| n.is_generated()) {
        return;
    }
    let own = node.filter(|n| !n.is_around_a_text());
    if let Some(node_id) = own.map(|n| n.node_id) {
        let d = &layout_box.dimensions;
        // Where the border box paints (compat round 7 1d — the box
        // transform table): `getBoundingClientRect` reads this, the
        // offset* / client* sizes stay the layout's (CSSOM View).
        let border = layout::Rect {
            x: d.content.x - d.padding.left - d.border.left,
            y: d.content.y - d.padding.top - d.border.top,
            width: d.border.left
                + d.padding.left
                + d.content.width
                + d.padding.right
                + d.border.right,
            height: d.border.top
                + d.padding.top
                + d.content.height
                + d.padding.bottom
                + d.border.bottom,
        };
        let painted = (!transforms.is_empty())
            .then(|| transforms.map_rect(node_id, border))
            .filter(|p| *p != border);
        // A node laid out across lines has a box per line (compat round 7
        // 3g): the rect is their union, each line's box a client rect.
        if let Some(existing) = out.get_mut(&node_id) {
            merge_fragment(existing, border, painted.unwrap_or(border));
            for child in &layout_box.children {
                collect_layout_rects(child, scrolls, transforms, out);
            }
            return;
        }
        out.insert(
            node_id,
            js::ElementRect {
                painted,
                x: border.x,
                y: border.y,
                width: border.width,
                height: border.height,
                client_width: d.padding.left + d.content.width + d.padding.right,
                client_height: d.padding.top + d.content.height + d.padding.bottom,
                content_left: d.padding.left,
                content_top: d.padding.top,
                content_width: d.content.width,
                content_height: d.content.height,
                container: scroll::container_of(scrolls, node_id),
                pin_link: scrolls.frame(node_id).map(|frame| frame.link),
                fragments: Vec::new(),
                border_left: d.border.left,
                border_top: d.border.top,
                position: node.map_or(js::BoxPosition::Static, |n| match n.value("position") {
                    Some(css::Value::Keyword(k)) if k == "fixed" => js::BoxPosition::Fixed,
                    Some(css::Value::Keyword(k))
                        if k == "relative" || k == "absolute" || k == "sticky" =>
                    {
                        js::BoxPosition::Positioned
                    }
                    _ => js::BoxPosition::Static,
                }),
            },
        );
    }
    for child in &layout_box.children {
        collect_layout_rects(child, scrolls, transforms, out);
    }
}

/// Folds another line's box of the same node into its rect: the border
/// box and client sizes become the union, both boxes are listed.
fn merge_fragment(rect: &mut js::ElementRect, border: layout::Rect, painted: layout::Rect) {
    let first_border = layout::Rect {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
    };
    if rect.fragments.is_empty() {
        rect.fragments.push(rect.painted.unwrap_or(first_border));
    }
    rect.fragments.push(painted);
    let union = rect_union(first_border, border);
    let painted_union = rect_union(rect.painted.unwrap_or(first_border), painted);
    rect.painted = (painted_union != union).then_some(painted_union);
    // The other sizes grow with the box (an inline element's are the
    // bounding box's, as `offsetWidth` is in Chrome).
    let (grow_w, grow_h) = (union.width - rect.width, union.height - rect.height);
    rect.client_width += grow_w;
    rect.client_height += grow_h;
    rect.content_width += grow_w;
    rect.content_height += grow_h;
    rect.x = union.x;
    rect.y = union.y;
    rect.width = union.width;
    rect.height = union.height;
}

fn rect_union(a: layout::Rect, b: layout::Rect) -> layout::Rect {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    layout::Rect {
        x,
        y,
        width: (a.x + a.width).max(b.x + b.width) - x,
        height: (a.y + a.height).max(b.y + b.height) - y,
    }
}

impl BrowserState {
    /// The view the cache just let go of (compat round 8 1d). Freeing a
    /// page's trees — the layout boxes, the styled nodes each holds, the
    /// display list — took enwiki about 31 ms and daum about 23 ms of every
    /// rebuilt frame (`r8-base`), before the frame could be shown. A
    /// window keeps it here until its embedder takes it
    /// ([`BrowserState::take_retired_view`]) and drops it once the frame is
    /// presented. At most one is kept: an embedder that never takes it
    /// pays for the older one at the next rebuild, as before. Anything else
    /// (the agent, tests) frees it at once.
    pub(super) fn retire_view(&mut self, view: Option<Rc<DocumentView>>) {
        if self.progressive_load {
            let older = std::mem::replace(&mut self.retired_view, view);
            drop(older);
        }
    }

    /// The view a rebuild let go of, to drop after the frame is presented
    /// (`mb-shell` hands it to `Frame::after_present`). `None` when no
    /// rebuild retired one since the last call.
    pub fn take_retired_view(&mut self) -> Option<Rc<DocumentView>> {
        self.retired_view.take()
    }
}

/// Partial style passes in a row that the sheets made run whole
/// ([`style::Restyle::sheets_force_whole`]) before the view cache stops
/// keeping passes for [`RESTYLE_REST`] rebuilds (compat round 8 3단계: on
/// enwiki every pass once ran whole, and the copy kept for nothing cost
/// about 8 ms a rebuild). Whole passes a page's loading or a state change
/// caused don't count — on daum three while loading once stopped the
/// keeping for the mouse moves after.
const RESTYLE_MISSES_BEFORE_REST: u8 = 3;
const RESTYLE_REST: u8 = 8;
/// What the reports say of a rebuild that kept no pass to rest.
const RESTING: &str = "resting after passes the sheets made whole";
