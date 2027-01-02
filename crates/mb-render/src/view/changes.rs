// What a rebuilt view changed against the one before it (compat round 8
// 0a): which boxes' computed values moved — and whether every moved value
// is paint-only (`style::property_effect`) — and which boxes moved or
// resized. Diagnostics: `frame_replay` prints it for the slow frames, so
// round 8 can tell a paint-only change (stage 2) from one that needs a
// partial layout (stage 4). Never on the frame path unless asked for.

use std::collections::{BTreeMap, BTreeSet};

use super::*;

/// The view-building time split into its passes (compat round 8 0a). Wall
/// clock, for a person to read — never part of an observation.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BuildTimes {
    pub style_ms: f64,
    pub layout_ms: f64,
    /// Clip, scroll and transform tables.
    pub tables_ms: f64,
    pub paint_ms: f64,
    /// Link targets.
    pub links_ms: f64,
}

impl BuildTimes {
    pub fn total_ms(&self) -> f64 {
        self.style_ms + self.layout_ms + self.tables_ms + self.paint_ms + self.links_ms
    }
}

/// [`style_changes`]' answer.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StyleChanges {
    /// Boxes in both views whose computed values differ, with the names of
    /// the properties that did (set, cleared or changed).
    pub restyled: BTreeMap<layout::BoxKey, BTreeSet<String>>,
    /// Keys with boxes in the new view only / the old view only.
    pub appeared: BTreeSet<layout::BoxKey>,
    pub disappeared: BTreeSet<layout::BoxKey>,
    /// Keys whose boxes moved or resized (or split into a different number
    /// of boxes).
    pub moved: BTreeSet<layout::BoxKey>,
    /// Where a partial layout could have started, and whether it would
    /// have held (compat round 8 4단계 — `boundary.rs`).
    pub boundaries: super::boundary::Boundaries,
}

impl StyleChanges {
    /// Nothing differs.
    pub fn is_empty(&self) -> bool {
        self.restyled.is_empty()
            && self.appeared.is_empty()
            && self.disappeared.is_empty()
            && self.moved.is_empty()
    }

    /// Every restyled property is paint-only, and no box came, went or
    /// moved: the old layout would have been right.
    pub fn paint_only(&self) -> bool {
        self.appeared.is_empty()
            && self.disappeared.is_empty()
            && self.moved.is_empty()
            && self
                .restyled
                .values()
                .flatten()
                .all(|name| style::property_effect(name) == style::PropertyEffect::Paint)
    }

    /// How many restyled boxes changed each property, most first.
    pub fn property_counts(&self) -> Vec<(String, usize)> {
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for name in self.restyled.values().flatten() {
            *counts.entry(name).or_default() += 1;
        }
        let mut rows: Vec<(String, usize)> = counts
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect();
        rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        rows
    }
}

/// What differs between two views of the same document, box by box
/// (keyed by [`layout::BoxKey`] — a node with several boxes compares them
/// in tree order). Anonymous boxes have no key and are skipped; their
/// changes show through their keyed neighbours' geometry.
pub fn style_changes(old: &DocumentView, new: &DocumentView) -> StyleChanges {
    let old_boxes = boxes_by_key(&old.layout_root);
    let new_boxes = boxes_by_key(&new.layout_root);
    let mut changes = StyleChanges::default();
    for (key, olds) in &old_boxes {
        let Some(news) = new_boxes.get(key) else {
            changes.disappeared.insert(*key);
            continue;
        };
        let (old_values, new_values) = (&olds[0].0.specified_values, &news[0].0.specified_values);
        if old_values != new_values {
            let names: BTreeSet<String> = old_values
                .keys()
                .chain(new_values.keys())
                .filter(|name| old_values.get(name) != new_values.get(name))
                .cloned()
                .collect();
            changes.restyled.insert(*key, names);
        }
        let dims = |boxes: &Vec<(&style::NodeStyle, layout::Dimensions)>| {
            boxes.iter().map(|(_, d)| *d).collect::<Vec<_>>()
        };
        if dims(olds) != dims(news) {
            changes.moved.insert(*key);
        }
    }
    changes.appeared = new_boxes
        .keys()
        .filter(|key| !old_boxes.contains_key(key))
        .copied()
        .collect();
    let old_keys = old_boxes.keys().copied().collect();
    if let (Some(old_styled), Some(new_styled)) = (&old.styled, &new.styled) {
        changes.boundaries = super::boundary::boundaries(
            (&old.layout_root, old_styled),
            (&new.layout_root, new_styled),
            &changes,
            &old_keys,
        );
    }
    changes
}

type KeyedBoxes<'a> = BTreeMap<layout::BoxKey, Vec<(&'a style::NodeStyle, layout::Dimensions)>>;

fn boxes_by_key(root: &layout::LayoutBox) -> KeyedBoxes<'_> {
    fn walk<'a>(layout_box: &'a layout::LayoutBox, out: &mut KeyedBoxes<'a>) {
        if let Some(styled) = layout_box.styled_node() {
            out.entry(layout::BoxKey::of(styled))
                .or_default()
                .push((styled, layout_box.dimensions));
        }
        for child in &layout_box.children {
            walk(child, out);
        }
    }
    let mut out = BTreeMap::new();
    walk(root, &mut out);
    out
}
