// Whose fonts are installed. The font system is one for the process
// (`mb_render::font_system`), so a page puts its own in before anything of
// it is measured: when its document lands, before its scripts, and at the
// start of any frame that finds another page's there.
//
// The fonts of the document as it came are loaded with it (`crate::fonts`).
// The ones a script adds, in a `<style>`, a `<link>` or by `insertRule`, are
// asked for by the frame whose layout reads the rule, and the ones that are
// for some characters only (`unicode-range`) by the frame whose text has one.
// The page is laid out again in the frame that has them. The probe, the agent
// and tests wait for them there, up to `FONT_WAIT`; a window goes on drawing.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use mb_render::font_system::{WantedFonts, font_set_key, hold, install_font_set, want_fonts_into};

use super::BrowserState;
use super::CHROME_HEIGHT;
use crate::css::media::MediaContext;
use crate::fonts::{self, FONT_WAIT, Fetched, FontFiles, FontRule, MAX_FONTS};
use crate::input::WindowInput;
use crate::js::wake::WakeSlot;
use crate::net::Url;
use crate::render::DisplayCommand;

/// How often one frame is laid out again for fonts. More can wait for the
/// next one.
pub const MAX_FONT_ROUNDS: usize = 4;

/// The `@font-face` rules of a document now, and the files on their way.
#[derive(Debug, Default)]
pub(super) struct FontLoads {
    /// `None` before the document's first layout.
    rules: Option<Vec<FontRule>>,
    /// What `rules` were read under. `None`: the sheets changed since.
    media: Option<MediaContext>,
    /// Of the fonts for some characters only, the ones that text had one of
    /// since the last frame looked.
    needed: WantedFonts,
    /// All that it had one of.
    wanted: HashSet<Arc<str>>,
    pending: HashMap<String, mpsc::Receiver<Fetched>>,
    /// How many were asked for: a page that makes up addresses forever stops
    /// at `MAX_FONTS`.
    started: usize,
    /// How long the document's load and its frames stood still for fonts.
    waited: Duration,
}

impl FontLoads {
    pub(super) fn loading(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Those of a document that is landing with `files`.
    pub(super) fn after(files: &mut FontFiles) -> Self {
        Self {
            waited: std::mem::take(&mut files.waited),
            ..Self::default()
        }
    }

    /// The same, in the place of another document of the same browser. What
    /// that one's text needed is of no use, but for the files that didn't come:
    /// after a reload the window has the same text already, in the fonts
    /// without them, and doesn't paint it again to find out.
    pub(super) fn next(&self, files: &mut FontFiles) -> Self {
        let on_their_way = self.pending.keys().map(|url| Arc::from(url.as_str()));
        *hold(&self.needed) = on_their_way.collect();
        Self {
            needed: self.needed.clone(),
            ..Self::after(files)
        }
    }

    pub(super) fn sheets_changed(&mut self) {
        self.media = None;
    }

    /// The files that are in; every one of them, waiting, with `wait`.
    fn arrived(&mut self, wait: bool) -> Vec<(String, Fetched)> {
        let mut arrived = Vec::new();
        self.pending.retain(|url, receiver| {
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

    /// Ask for a file, once. `false`: no more of them.
    fn ask(&mut self, url: &str, wake: &WakeSlot) -> bool {
        if self.pending.contains_key(url) {
            return true;
        }
        if self.started >= MAX_FONTS {
            return false;
        }
        self.started += 1;
        let (sender, receiver) = mpsc::channel();
        let (asked, wake) = (url.to_string(), wake.clone());
        crate::async_runtime::handle().spawn_blocking(move || {
            let _ = sender.send(fonts::fetch(&asked));
            wake.ring();
        });
        self.pending.insert(url.to_string(), receiver);
        true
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
        want_fonts_into(&self.font_loads.needed);
    }

    /// The fonts asked for that came since the last frame, before this one is
    /// laid out.
    pub(super) fn poll_added_fonts(&mut self) {
        if !self.font_loads.pending.is_empty() {
            self.choose_fonts(false);
        }
    }

    /// Bring the page's fonts in line with the `@font-face` rules of the
    /// sheets the frame was just laid out with. `true`: they changed, and it
    /// has to be laid out again.
    pub(super) fn load_added_fonts(
        &mut self,
        viewport_width: usize,
        viewport_height: usize,
    ) -> bool {
        // A frame's document is drawn with the page's fonts.
        if !self.system_fonts || self.is_embedded() {
            return false;
        }
        let page_height = (viewport_height as f32 - CHROME_HEIGHT).max(0.0) as usize;
        let media = MediaContext::new(viewport_width as f32, page_height as f32);
        let mut stale = false;
        if self.font_loads.media != Some(media) {
            self.font_loads.media = Some(media);
            let rules = Some(self.font_rules(&media));
            stale = rules != self.font_loads.rules;
            self.font_loads.rules = rules;
        }
        let loads = &mut self.font_loads;
        for url in std::mem::take(&mut *hold(&loads.needed)) {
            stale |= loads.wanted.insert(url);
        }
        stale && self.choose_fonts(true)
    }

    /// The last frame's display list, with the fonts that some of its text
    /// turned out to need after it was laid out (a field's when it is painted,
    /// an `<iframe>`'s). `None` when there are none. Runs nothing of the page.
    pub fn display_list_with_new_fonts(
        &mut self,
        viewport_width: usize,
        viewport_height: usize,
        input: &WindowInput,
    ) -> Option<Vec<DisplayCommand>> {
        if !(self.needs_fonts() && self.load_added_fonts(viewport_width, viewport_height)) {
            return None;
        }
        let view = self.build_or_reuse_view(viewport_width, viewport_height, false);
        self.lay_out_frames(&view, input);
        let scene = self.scene(viewport_width, &view, input);
        Some(scene.into_commands())
    }

    /// Whether the next frame has fonts to ask for: some text is measured
    /// after this one looked, in a frame's document or when it is painted.
    pub(super) fn needs_fonts(&self) -> bool {
        !hold(&self.font_loads.needed).is_subset(&self.font_loads.wanted)
    }

    /// Put in the fonts of the rules as the files come, and ask for the files
    /// that are missing. Whether the fonts changed.
    fn choose_fonts(&mut self, mut stale: bool) -> bool {
        let before = self.font_set;
        loop {
            let loads = &mut self.font_loads;
            let wait = !self.progressive_load && loads.waited < FONT_WAIT;
            let since = Instant::now();
            let arrived = loads.arrived(wait);
            loads.waited += since.elapsed();
            if arrived.is_empty() && !stale {
                break;
            }
            stale = false;
            self.font_files.by_address.extend(arrived);
            // Taken out: asking adds to the loads.
            let rules = loads.rules.take().unwrap_or_default();
            let wake = self.session.wake();
            let wanted = std::mem::take(&mut loads.wanted);
            let fonts = fonts::choose(&rules, &self.font_files, true, &wanted, |url| {
                loads.ask(url, wake)
            });
            loads.wanted = wanted;
            loads.rules = Some(rules);
            self.font_files.by_rules |= !fonts.is_empty();
            if self.font_files.by_rules && fonts != self.font_data {
                self.font_data = fonts;
                self.font_set = None;
                self.sync_fonts();
            }
        }
        self.font_set != before
    }

    fn font_rules(&self, media: &MediaContext) -> Vec<FontRule> {
        let addresses = self.js.sheet_addresses(&self.sheet_list);
        let mut rules = Vec::new();
        for (sheet, address) in self.parsed_stylesheets.iter().zip(addresses) {
            let address = address.and_then(|url| Url::parse(&url).ok());
            let base = address.as_ref().or(self.font_files.document.as_ref());
            rules.extend(fonts::rules_of(sheet, base, media));
        }
        rules
    }
}
