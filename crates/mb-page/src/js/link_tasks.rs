use super::*;

impl JsRuntime {
    /// Activate the dynamic link sheets fetched since the last call (all of
    /// them, waiting, unless the shell said not to wait) and fire `load` /
    /// `error` at their links, as tasks (compat round 5 3c).
    /// Returns whether there were any. Called from the
    /// [`Self::drain_pending_jobs`] loop, never from inside a JS call.
    pub(super) fn run_link_tasks(&mut self) -> bool {
        let waits = self.waits_until().is_some();
        let mut link_sheets = self.link_sheets.borrow_mut();
        link_sheets.forget_unwanted(&self.dom.borrow());
        let tasks = link_sheets.take_tasks(waits);
        drop(link_sheets);
        if tasks.is_empty() {
            return false;
        }
        for task in tasks {
            // (The `load` of one before may have changed it.)
            if !task.is_wanted(&self.dom.borrow()) {
                continue;
            }
            let css = task.css.wait(&self.console);
            let ok = css.is_some();
            if let Some(css) = css {
                self.link_sheets
                    .borrow_mut()
                    .activate(task.node, task.url, css);
                // A new sheet is a style change: every revision-keyed
                // cache (the view, `getComputedStyle`, live collections
                // keyed on attributes) must miss.
                self.dom.borrow_mut().touch();
            }
            self.settle_link(task.node.raw(), ok);
        }
        true
    }

    fn settle_link(&self, node: u32, ok: bool) {
        self.with_page(|ctx| {
            if let Ok(settled) = ctx.globals().get::<_, Function<'_>>("__mb_link_settled") {
                let _ = crate::js::survey_hooks::keep_stop(&ctx, settled.call::<_, ()>((node, ok)));
            }
        });
    }

    /// Seed the per-link sheets with the document's own stylesheet links
    /// (compat round 5 3c): each one whose `href` resolves against the
    /// document URL to a key of `fetched` (absolute URL → CSS, the
    /// navigation's pre-fetch) gets that sheet; the rest (failed, not
    /// fetched) fire `error` with the others' `load` once parsing ends
    /// ([`Self::fire_document_link_events`]). Call after
    /// [`Self::set_location_url`].
    pub fn install_link_sheets(&self, fetched: &HashMap<String, String>) {
        let base = crate::net::Url::parse(&self.location_url.borrow()).ok();
        let document = self.dom.borrow();
        let mut sheets = self.link_sheets.borrow_mut();
        let mut document_links = Vec::new();
        for id in links::stylesheet_links(&document) {
            let href = document
                .element_data(id)
                .and_then(|e| e.attributes.get("href"))
                .map(|h| h.trim())
                .filter(|h| !h.is_empty());
            let (Some(href), Some(base)) = (href, base.as_ref()) else {
                continue;
            };
            let Ok(url) = base.resolve(href) else {
                continue;
            };
            let url = url.to_string();
            match fetched.get(&url) {
                Some(css) => {
                    sheets.activate(id, url, css.clone());
                    document_links.push((id.raw(), true));
                }
                None => document_links.push((id.raw(), false)),
            }
        }
        sheets.set_document_links(document_links);
    }

    /// The document's stylesheet links fire `load` / `error`, tree order —
    /// once, when parsing ends (`BrowserState::run_scripts`; their sheets
    /// were active from the start, like a script-blocking sheet's).
    pub fn fire_document_link_events(&mut self) {
        let links = self.link_sheets.borrow_mut().take_document_links();
        if links.is_empty() {
            return;
        }
        for (node, ok) in links {
            self.settle_link(node, ok);
        }
        self.drain_pending_jobs();
    }

    /// Bring a document-order sheet list (`sheet_list.rs` — compat round 5
    /// 3c2) up to date with the document and its link sheets; `base`
    /// first. Returns whether `sheets` changed.
    pub(crate) fn refresh_sheet_list(
        &self,
        list: &mut sheet_list::SheetList,
        sheets: &mut Vec<crate::css::Stylesheet>,
        base: &str,
    ) -> bool {
        list.refresh(sheets, base, &self.dom.borrow(), &self.link_sheets.borrow())
    }

    /// [`sheet_list::SheetList::addresses`] with this document's links.
    pub(crate) fn sheet_addresses(&self, list: &sheet_list::SheetList) -> Vec<Option<String>> {
        list.addresses(&self.link_sheets.borrow())
    }

    /// Rewrite every active link sheet's text and restyle (the compat
    /// probe's `:defined` what-if — it used to replace the joined
    /// external sheet, which is no longer one sheet since 3c2).
    pub fn rewrite_link_sheets(&self, f: impl FnMut(&str) -> String) {
        self.link_sheets.borrow_mut().rewrite(f);
        self.dom.borrow_mut().touch();
    }

    /// The composed link sheet's key for the document now (`links.rs`).
    pub fn link_sheet_key(&self) -> links::ComposeKey {
        links::compose_key(&self.dom.borrow(), &self.link_sheets.borrow())
    }

    /// The link sheets' text for `key`.
    pub fn compose_link_sheets(&self, key: &links::ComposeKey) -> String {
        links::compose(key, &self.link_sheets.borrow())
    }

    /// Every active link sheet's URL and text, tree order — with the ones
    /// the page's scripts linked (`links.rs`). For the compat probe.
    pub fn active_link_sheets(&self) -> Vec<(String, String)> {
        let sheets = self.link_sheets.borrow();
        links::compose_key(&self.dom.borrow(), &sheets)
            .1
            .iter()
            .filter_map(|(node, _)| sheets.by_node(*node))
            .map(|sheet| (sheet.url.clone(), sheet.css.clone()))
            .collect()
    }

    /// The rules a `<style>`'s sheet holds while CSSOM edits stand
    /// (`insertRule` / `deleteRule` — compat round 7 2f), joined; `None`
    /// when its sheet is its text. The compat probe counts these as the
    /// element's inline CSS.
    pub fn style_sheet_cssom_text(&self, id: crate::dom::NodeId) -> Option<String> {
        let document = self.dom.borrow();
        let text = super::cssom::style_text(&document, id);
        self.link_sheets
            .borrow()
            .cssom
            .rules(id, &text)
            .map(|rules| rules.join("\n"))
    }
}
