// One frame as a window paints it (compat round 7 4a): the page's commands
// in page-area coordinates, the page's vertical offset in the window, and
// what is painted over it (the chrome strip, an embedder's badges) in
// window coordinates. Kept apart so a window can tell a scroll — the same
// page commands at a new offset — from a change, move the pixels it
// already has and raster only the band the scroll uncovered
// (`mb-shell`'s `Canvas`). `flatten` gives the one list everything else
// reads (tests, the agent's renders).

use super::{DisplayCommand, translate};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FrameScene {
    /// The number of the page's document. One that looks like the last has
    /// to be painted all the same: that is when some of its text says which
    /// fonts it needs.
    pub document: u64,
    /// The page's commands (scroll containers and pinned boxes already
    /// moved by the frame's scroll state), drawn `page_y` lower.
    pub page: Vec<DisplayCommand>,
    /// Where page y = 0 lands in the window: the page area's top minus the
    /// page's scroll offset.
    pub page_y: f32,
    /// The top of the page area in the window (CSS px). Above it the
    /// overlay paints the chrome; the page shows only below it.
    pub page_top: f32,
    /// Painted after the page, window coordinates.
    pub overlay: Vec<DisplayCommand>,
    /// The first `chrome_len` overlay commands are the chrome strip: they
    /// paint only above `page_top` (whatever their text's conservative
    /// bounds say), so a scroll never has to repaint them over the page.
    pub chrome_len: usize,
}

impl FrameScene {
    /// A frame that is one flat list (no page part — nothing to move).
    pub fn from_commands(commands: Vec<DisplayCommand>) -> Self {
        Self {
            overlay: commands,
            ..Self::default()
        }
    }

    /// The frame as one list in window coordinates, paint order.
    pub fn flatten(&self) -> Vec<DisplayCommand> {
        let mut commands = translate(self.page.clone(), 0.0, self.page_y);
        commands.extend(self.overlay.iter().cloned());
        commands
    }

    /// [`Self::flatten`], consuming.
    pub fn into_commands(self) -> Vec<DisplayCommand> {
        let mut commands = translate(self.page, 0.0, self.page_y);
        commands.extend(self.overlay);
        commands
    }
}
