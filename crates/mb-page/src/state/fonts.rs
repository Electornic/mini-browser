// Whose fonts are installed. The font system is one for the process
// (`mb_render::font_system`), so a page puts its own in before anything of
// it is measured: when its document lands, before its scripts, and at the
// start of any frame that finds another page's there.

use mb_render::font_system::{font_set_key, install_font_set};

use super::BrowserState;

impl BrowserState {
    /// Draw this browser's pages with the machine's fonts and the ones they
    /// bring. Off by default: without fonts a layout is the same on every
    /// machine. Turn it on before the first page lands.
    pub fn set_system_fonts(&mut self, on: bool) {
        self.system_fonts = on;
    }

    /// The page's fonts into the font system, if they aren't there. Asked
    /// every frame, so it compares keys; `font_set` is made once a document.
    pub(super) fn sync_fonts(&mut self) {
        if !self.system_fonts {
            return;
        }
        let key = *self
            .font_set
            .get_or_insert_with(|| font_set_key(&self.font_data));
        install_font_set(&self.font_data, key);
    }
}
