// Whose fonts are installed. The font system is one for the process
// (`mb_render::font_system`), so a page puts its own in before anything of
// it is measured: when its document lands, before its scripts, and at the
// start of any frame that finds another page's there.
//
// The fonts of the document as it came are loaded with it (`crate::fonts`).
// The ones a script adds, in a `<style>`, a `<link>` or by `insertRule`, are
// asked for by the frame that finds the rule, and the page is laid out again
// in the frame that has them. The probe, the agent and tests wait for them
// there; a window goes on drawing.

use std::sync::mpsc;

use mb_render::font_system::{font_set_key, install_font_set};

use super::BrowserState;
use super::CHROME_HEIGHT;
use crate::css::media::MediaContext;
use crate::fonts::{self, Fetched, FontRule};
use crate::net::Url;

/// Font files that scripts may make one document ask for (a page that makes
/// up addresses forever stops here).
const MAX_ADDED_FONTS: usize = 500;

/// The `@font-face` rules of a document now, and the files on their way.
#[derive(Debug, Default)]
pub(super) struct FontLoads {
    rules: Vec<FontRule>,
    /// What `rules` were read under. `None`: the sheets changed since.
    media: Option<MediaContext>,
    pending: Vec<(String, mpsc::Receiver<Fetched>)>,
    started: usize,
}

impl FontLoads {
    pub(super) fn sheets_changed(&mut self) {
        self.media = None;
    }

    /// The files that are in; every one of them, waiting, with `wait`.
    fn arrived(&mut self, wait: bool) -> Vec<(String, Fetched)> {
        let mut arrived = Vec::new();
        self.pending.retain(|(url, receiver)| {
            let file = if wait {
                receiver.recv().unwrap_or(None)
            } else {
                match receiver.try_recv() {
                    Err(mpsc::TryRecvError::Empty) => return true,
                    file => file.unwrap_or(None),
                }
            };
            arrived.push((url.clone(), file));
            false
        });
        arrived
    }
}

impl BrowserState {
    /// Draw this browser's pages with the machine's fonts and the ones they
    /// bring. Off by default: without fonts a layout is the same on every
    /// machine. Turn it on before the first page lands.
    pub fn set_system_fonts(&mut self, on: bool) {
        self.system_fonts = on;
    }

    /// The page's fonts into the font system, if they aren't there. Asked
    /// every frame, so it compares keys; `font_set` is made once for a set.
    pub(super) fn sync_fonts(&mut self) {
        if !self.system_fonts {
            return;
        }
        let key = *self
            .font_set
            .get_or_insert_with(|| font_set_key(&self.font_data));
        install_font_set(&self.font_data, key);
    }

    /// Bring the page's fonts in line with its `@font-face` rules, before the
    /// frame lays it out.
    pub(super) fn load_added_fonts(&mut self, viewport_width: usize, viewport_height: usize) {
        // A frame's document is drawn with the page's fonts.
        if !self.system_fonts || self.is_embedded() {
            return;
        }
        let revision = self.parsed_document.borrow().revision();
        self.refresh_stylesheets(revision);
        let page_height = (viewport_height as f32 - CHROME_HEIGHT).max(0.0) as usize;
        let media = MediaContext::new(viewport_width as f32, page_height as f32);
        let mut changed = false;
        if self.font_loads.media != Some(media) {
            self.font_loads.media = Some(media);
            let rules = self.font_rules(&media);
            if rules != self.font_loads.rules {
                self.font_loads.rules = rules;
                changed = true;
            }
        }
        let wait = !self.progressive_load;
        loop {
            let arrived = self.font_loads.arrived(wait);
            if arrived.is_empty() && !changed {
                return;
            }
            changed = false;
            self.font_files.extend(arrived);
            let (fonts, missing) = fonts::choose(&self.font_loads.rules, &self.font_files, true);
            for url in missing {
                changed |= !self.ask_for_font(url);
            }
            if fonts != self.font_data {
                self.font_data = fonts;
                self.font_set = None;
                self.sync_fonts();
            }
        }
    }

    fn font_rules(&self, media: &MediaContext) -> Vec<FontRule> {
        let addresses = self.js.sheet_addresses(&self.sheet_list);
        let mut rules = Vec::new();
        for (sheet, address) in self.parsed_stylesheets.iter().zip(addresses) {
            let address = address.and_then(|url| Url::parse(&url).ok());
            let base = address.as_ref().or(self.current_url.as_ref());
            rules.extend(fonts::rules_of(sheet, base, media));
        }
        rules
    }

    /// `false`: not asked for any more, it counts as missing.
    fn ask_for_font(&mut self, url: String) -> bool {
        let loads = &mut self.font_loads;
        if loads.pending.iter().any(|(asked, _)| *asked == url) {
            return true;
        }
        if loads.started >= MAX_ADDED_FONTS {
            self.font_files.insert(url, None);
            return false;
        }
        loads.started += 1;
        let (sender, receiver) = mpsc::channel();
        let wake = self.session.wake().clone();
        let asked = url.clone();
        crate::async_runtime::handle().spawn_blocking(move || {
            let _ = sender.send(fonts::fetch(&asked));
            wake.ring();
        });
        loads.pending.push((url, receiver));
        true
    }
}
