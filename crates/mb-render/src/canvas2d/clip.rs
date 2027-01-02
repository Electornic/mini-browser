//! `clip()`: coverage per canvas pixel, and the budget it is held under.

use std::cell::Cell;
use std::rc::Rc;

use tiny_skia::{FillRule, Mask, Path, Transform};

use super::MAX_CLIP_PIXELS;

/// The region drawing is kept to.
#[derive(Debug)]
pub(super) struct ClipMask {
    /// `None` past the budget: nothing is drawn through it.
    mask: Option<Mask>,
    pixels: u64,
    held: Rc<Cell<u64>>,
}

impl ClipMask {
    /// `current` intersected with `path` (canvas pixels; `None` = empty). A
    /// clip that a saved state still holds is copied.
    pub(super) fn intersected(
        current: Option<Rc<Self>>,
        path: Option<&Path>,
        rule: FillRule,
        (width, height): (u32, u32),
        held: &Rc<Cell<u64>>,
    ) -> Self {
        let mut clip = match current.map(Rc::try_unwrap) {
            Some(Ok(clip)) => clip,
            Some(Err(shared)) => Self::holding(held, || shared.mask.clone()),
            None => {
                let mut clip = Self::holding(held, || Mask::new(width, height));
                if let (Some(mask), Some(path)) = (&mut clip.mask, path) {
                    mask.fill_path(path, rule, true, Transform::identity());
                }
                return clip;
            }
        };
        if let Some(mask) = &mut clip.mask {
            match path {
                Some(path) => mask.intersect_path(path, rule, true, Transform::identity()),
                None => mask.clear(),
            }
        }
        clip
    }

    /// `make`'s mask, if the budget has room for a canvas-sized one.
    fn holding(held: &Rc<Cell<u64>>, make: impl FnOnce() -> Option<Mask>) -> Self {
        let mut clip = Self {
            mask: None,
            pixels: 0,
            held: held.clone(),
        };
        // Only the last one can go past: at most one canvas over.
        if held.get() < MAX_CLIP_PIXELS {
            clip.mask = make();
        }
        if let Some(mask) = &clip.mask {
            clip.pixels = u64::from(mask.width()) * u64::from(mask.height());
            held.set(held.get() + clip.pixels);
        }
        clip
    }

    /// What `clip` lets through is forgotten: nothing is drawn through it.
    pub(super) fn shut(clip: &mut Option<Rc<Self>>) {
        if let Some(clip) = clip {
            *clip = Rc::new(Self {
                mask: None,
                pixels: 0,
                held: clip.held.clone(),
            });
        }
    }

    pub(super) fn holds_pixels(&self) -> bool {
        self.pixels > 0
    }

    pub(super) fn mask(&self) -> Option<&Mask> {
        self.mask.as_ref()
    }
}

impl Drop for ClipMask {
    fn drop(&mut self) {
        self.held.set(self.held.get() - self.pixels);
    }
}
