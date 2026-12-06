use super::*;

// ---------------------------------------------------------------------------
// Layout anomalies
// ---------------------------------------------------------------------------

#[derive(Default)]
pub(super) struct Anomalies {
    pub(super) boxes: usize,
    /// Boxes holding text that came out narrower than ~one glyph.
    pub(super) slivers: Vec<String>,
    /// Round 4 P3: the same test per line — `width ÷ (chars ÷ lines) < 3px`
    /// (a wrapped paragraph isn't a sliver; 3차 5b's bbc +29).
    pub(super) slivers_lines: usize,
    /// Large boxes (> 100×40) with no text and no element children painted
    /// inside, i.e. likely placeholders whose content went missing.
    pub(super) offscreen: Vec<String>,
    pub(super) text_boxes: usize,
    pub(super) widest: f32,
    /// The widest box: its element ancestry, declared `width`, and layout
    /// path (step 5: GitHub's widest box should reach viewport scale).
    pub(super) widest_label: String,
    // --- round 4 step 3 P (docs/compat-round4.md 3단계) ---
    /// Boxes whose content box is wider than the viewport.
    pub(super) wide_boxes: usize,
    /// … of which the outermost ones (parent no wider than the viewport):
    /// where the width first breaks out. First 20 listed in layout.txt.
    pub(super) wide_origins: usize,
    pub(super) wide_origin_lines: Vec<String>,
    /// The widest box's width-source table: one row per box from the root
    /// down to it (width, x, declarations, `white-space`, layout path).
    pub(super) widest_rows: Vec<String>,
    /// The widest box's `white-space`, and the outermost box on its path
    /// that is wider than the viewport (the 3c shape key).
    pub(super) widest_ws: String,
    pub(super) widest_origin: String,
    /// Table cells (`td`/`th` boxes) with text below them that came out
    /// narrower than half a pixel (3d: enwiki navbox group cells).
    pub(super) cells_zero_width: usize,
    pub(super) cells_zero_lines: Vec<String>,
    /// `<style>`/`<script>`/`<template>` elements that got a layout box
    /// (their source text would paint as page text).
    pub(super) unrendered: Vec<String>,
    // --- step 3 (overflow clipping) ---
    /// Nodes the engine's `ClipTable` clips.
    pub(super) clip_boxes: usize,
    /// Slivers under an ancestor that clips by style (`ClipStyle`, any kind).
    pub(super) slivers_in_clip: usize,
    /// Slivers under an sr-only-like ancestor (`ClipStyle::sr`).
    pub(super) slivers_in_sr: usize,
    /// Slivers the engine still paints (non-empty after the `ClipTable`).
    pub(super) slivers_painted: usize,
    /// … of which under an sr-only-like ancestor — step 3's target is 0.
    pub(super) slivers_sr_painted: usize,
    /// Text boxes with area that the `ClipTable` hides completely.
    pub(super) text_hidden_sr: usize,
    /// The same outside any sr-only-like ancestor, laid out wholly beside
    /// the page (x past its right edge or before 0 — off-screen carousel
    /// slides, panels): never on screen, clipped or not.
    pub(super) text_hidden_offpage: usize,
    /// … and the rest: on-page text a real-sized clip hides (collapsed
    /// list, line clamp — or a wrong clip rule / a box our layout put
    /// outside its container). Step 3's worst failure: each must be
    /// explained (listed in layout.txt, grouped by clip ancestor).
    pub(super) text_hidden_other: Vec<String>,
    pub(super) text_hidden_other_by_clip: BTreeMap<String, usize>,
    /// Page width, for the off-page test.
    pub(super) page_width: f32,
    /// Per element node: does any of its boxes show through its clip?
    pub(super) element_visible: BTreeMap<NodeId, bool>,
    /// Observed elements whose every box is clipped away — the agent's
    /// click refuses them ("clipped out of view", step 3b).
    pub(super) elements_clipped_out: Vec<String>,
    /// Text boxes the `ClipTable` cuts but doesn't hide.
    pub(super) text_cut: usize,
    /// … listed (first 100) with the visible part, for reviewing a change.
    pub(super) text_cut_lines: Vec<String>,
    /// `ClipGroup` commands in the frame's display list.
    pub(super) clip_groups: usize,
    /// First-viewport raster time, and the same list unclipped.
    pub(super) raster_ms: f64,
    pub(super) raster_unclipped_ms: f64,
}

/// The step 3 columns of `summary.tsv`.
#[derive(Default)]
pub(super) struct ClipCounts {
    pub(super) clip_boxes: usize,
    pub(super) slivers_in_clip: usize,
    pub(super) slivers_in_sr: usize,
    pub(super) slivers_painted: usize,
    pub(super) slivers_sr_painted: usize,
    pub(super) text_hidden: usize,
    pub(super) text_hidden_sr: usize,
    pub(super) text_hidden_offpage: usize,
    pub(super) text_hidden_other: usize,
    pub(super) text_cut: usize,
    pub(super) clip_groups: usize,
    pub(super) raster_ms: f64,
    pub(super) raster_unclipped_ms: f64,
    pub(super) elements_clipped_out: usize,
}

impl Anomalies {
    pub(super) fn clip_counts(&self) -> ClipCounts {
        ClipCounts {
            clip_boxes: self.clip_boxes,
            slivers_in_clip: self.slivers_in_clip,
            slivers_in_sr: self.slivers_in_sr,
            slivers_painted: self.slivers_painted,
            slivers_sr_painted: self.slivers_sr_painted,
            text_hidden: self.text_hidden_sr
                + self.text_hidden_offpage
                + self.text_hidden_other.len(),
            text_hidden_sr: self.text_hidden_sr,
            text_hidden_offpage: self.text_hidden_offpage,
            text_hidden_other: self.text_hidden_other.len(),
            text_cut: self.text_cut,
            clip_groups: self.clip_groups,
            raster_ms: self.raster_ms,
            raster_unclipped_ms: self.raster_unclipped_ms,
            elements_clipped_out: self.elements_clipped_out.len(),
        }
    }

    fn clip_headline(&self) -> String {
        format!(
            "clipping: {} clipped boxes; slivers {} in a clip by style ({} sr-only-like), {} still painted ({} sr-only-like); text boxes hidden by a clip {} sr-only-like + {} off-page + {} other, {} cut",
            self.clip_boxes,
            self.slivers_in_clip,
            self.slivers_in_sr,
            self.slivers_painted,
            self.slivers_sr_painted,
            self.text_hidden_sr,
            self.text_hidden_offpage,
            self.text_hidden_other.len(),
            self.text_cut
        )
    }

    pub(super) fn headline(&self) -> String {
        format!(
            "{} boxes, {} with text, {} text slivers (<3px per char), {} boxes off the left/top edge, {} style/script boxes, widest box {:.0}px",
            self.boxes,
            self.text_boxes,
            self.slivers.len(),
            self.offscreen.len(),
            self.unrendered.len(),
            self.widest
        )
    }

    pub(super) fn render(&self, page_width: f32) -> String {
        let mut text = format!(
            "{}\n{}\npage width {page_width}\nwidest box: {}\n",
            self.headline(),
            self.clip_headline(),
            self.widest_label
        );
        let _ = writeln!(
            text,
            "\n## widest box: width sources, root → box (content width, x, parent content width, white-space, width/min/max/flex-basis, layout kind)"
        );
        for line in &self.widest_rows {
            let _ = writeln!(text, "{line}");
        }
        let _ = writeln!(
            text,
            "\n## boxes wider than the viewport whose parent is not ({} boxes wider, {} such origins; first 20)",
            self.wide_boxes, self.wide_origins
        );
        for line in &self.wide_origin_lines {
            let _ = writeln!(text, "{line}");
        }
        let _ = writeln!(
            text,
            "\n## table cells with text narrower than 0.5px ({}; first 40)",
            self.cells_zero_width
        );
        for line in &self.cells_zero_lines {
            let _ = writeln!(text, "{line}");
        }
        let _ = writeln!(
            text,
            "\n## text slivers (first 60; clip = nearest ancestor that clips by style, sr: = sr-only-like; painted = what the clip table leaves)"
        );
        for line in self.slivers.iter().take(60) {
            let _ = writeln!(text, "{line}");
        }
        let _ = writeln!(
            text,
            "\n## on-page text hidden by a clip outside sr-only-like boxes — each needs a reason\n### by nearest clipping ancestor"
        );
        let mut by_clip: Vec<_> = self.text_hidden_other_by_clip.iter().collect();
        by_clip.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        for (clip, n) in by_clip {
            let _ = writeln!(text, "{n:5}  {clip}");
        }
        let _ = writeln!(
            text,
            "\n## observed elements clipped out (click refused: \"clipped out of view\")"
        );
        for line in &self.elements_clipped_out {
            let _ = writeln!(text, "{line}");
        }
        let _ = writeln!(text, "\n## text cut by a clip (first 100)");
        for line in &self.text_cut_lines {
            let _ = writeln!(text, "{line}");
        }
        let _ = writeln!(text, "### boxes (first 200)");
        for line in self.text_hidden_other.iter().take(200) {
            let _ = writeln!(text, "{line}");
        }
        let _ = writeln!(
            text,
            "\n## style/script/template elements with a layout box"
        );
        for line in &self.unrendered {
            let _ = writeln!(text, "{line}");
        }
        let _ = writeln!(text, "\n## off-page boxes (first 40)");
        for line in self.offscreen.iter().take(40) {
            let _ = writeln!(text, "{line}");
        }
        text
    }
}

pub(super) fn walk_layout(
    layout: &LayoutBox,
    document: &Document,
    clips: &ClipTable,
    out: &mut Anomalies,
) {
    let mut walk = Walk {
        document,
        clips,
        out,
        path: Vec::new(),
        boxes: Vec::new(),
    };
    walk.visit(layout, &ClipContext::default(), Affine::IDENTITY);
}

pub(super) struct Walk<'a> {
    document: &'a Document,
    clips: &'a ClipTable,
    out: &'a mut Anomalies,
    path: Vec<String>,
    /// The layout ancestors of the box being visited (step 3 P: the
    /// widest box's width-source table, wide origins).
    boxes: Vec<&'a LayoutBox>,
}

/// The styled node of a box, if it has one.
fn styled_of(layout: &LayoutBox) -> Option<&style::StyledNode> {
    match &layout.box_type {
        BoxType::BlockNode(n)
        | BoxType::FlexNode(n)
        | BoxType::GridNode(n)
        | BoxType::TableNode(n) => Some(n),
        BoxType::AnonymousBlock => None,
    }
}

/// A declared length-ish value, compactly (`auto` when absent).
pub(super) fn declared(node: &style::StyledNode, name: &str) -> String {
    match node.value(name) {
        None => "auto".into(),
        Some(Value::Length(v, unit)) => format!("{v}{}", format!("{unit:?}").to_lowercase()),
        Some(Value::Keyword(k)) => k.clone(),
        Some(Value::Number(n)) => format!("{n}"),
        Some(Value::Calc(_)) => "calc".into(),
        Some(_) => "?".into(),
    }
}

pub(super) fn keyword(node: &style::StyledNode, name: &str) -> String {
    match node.value(name) {
        Some(Value::Keyword(k)) => k.clone(),
        Some(_) => "?".into(),
        None => "-".into(),
    }
}

/// One row of the step 3 P width-source table.
fn width_row(
    document: &Document,
    depth: usize,
    layout: &LayoutBox,
    parent_width: Option<f32>,
) -> String {
    let rect = layout.dimensions.content;
    let styled = styled_of(layout);
    let label = styled.map_or_else(
        || "(anonymous)".to_string(),
        |n| ancestry(document, n.node_id, 0),
    );
    let decl = styled.map_or_else(String::new, |n| {
        format!(
            "w={} min={} max={} basis={} ws={}",
            declared(n, "width"),
            declared(n, "min-width"),
            declared(n, "max-width"),
            declared(n, "flex-basis"),
            keyword(n, "white-space")
        )
    });
    format!(
        "{depth:3} {:7.0} x={:<6.0} parent={:<7} {}  {}  {}",
        rect.width,
        rect.x,
        parent_width.map_or_else(|| "-".into(), |w| format!("{w:.0}")),
        box_label(layout),
        decl,
        label
    )
}

/// The clipping ancestors of a box by style alone — a classification for
/// the probe, deliberately independent of the engine's containing-block
/// rules (those live in `layout::clip`, which this probe also reads).
#[derive(Clone, Default)]
struct ClipContext {
    /// The nearest ancestor that clips its content by style.
    nearest: Option<String>,
    /// The nearest sr-only-like ancestor (`ClipStyle::sr`).
    sr: Option<String>,
}

/// How an element clips its content by style: `overflow` other than
/// `visible` on either axis, `clip: rect()` on an absolute/fixed box, or
/// `clip-path: inset()`. The root `<html>` and `<body>` (their overflow goes
/// to the viewport) and `display: inline` boxes (overflow doesn't apply)
/// don't count. `sr` = the sr-only / visually-hidden shape: a `clip` or
/// `clip-path`, or overflow on a box at most 2px wide or tall.
struct ClipStyle {
    sr: bool,
    label: String,
}

fn clip_style(layout: &LayoutBox, node: &style::StyledNode) -> Option<ClipStyle> {
    let NodeType::Element(element) = &node.node_type else {
        return None;
    };
    let tag = element.tag_name.to_ascii_lowercase();
    if tag == "html" || tag == "body" {
        return None;
    }
    let keyword = |name: &str| match node.value(name) {
        Some(Value::Keyword(k)) => Some(k.as_str()),
        _ => None,
    };
    if keyword("display") == Some("inline") {
        return None;
    }
    let clips_axis = |name: &str| {
        keyword(name)
            .or_else(|| keyword("overflow"))
            .is_some_and(|k| k != "visible")
    };
    let overflow = clips_axis("overflow-x") || clips_axis("overflow-y");
    let positioned = matches!(keyword("position"), Some("absolute" | "fixed"));
    let clip_rect = positioned
        && matches!(node.value("clip"), Some(Value::ClipBox(b)) if b.function == css::ClipFunction::Rect);
    let clip_path = matches!(
        node.value("clip-path"),
        Some(Value::ClipBox(b)) if b.function == css::ClipFunction::Inset
    );
    if !(overflow || clip_rect || clip_path) {
        return None;
    }
    let d = &layout.dimensions;
    let width = d.content.width + d.padding.left + d.padding.right + d.border.left + d.border.right;
    let height =
        d.content.height + d.padding.top + d.padding.bottom + d.border.top + d.border.bottom;
    let tiny = width <= 2.0 || height <= 2.0;
    let mut why = Vec::new();
    if overflow {
        why.push(format!("overflow {width:.0}x{height:.0}"));
    }
    if clip_rect {
        why.push("clip:rect".into());
    }
    if clip_path {
        why.push("clip-path:inset".into());
    }
    Some(ClipStyle {
        sr: clip_rect || clip_path || (overflow && tiny),
        label: format!("{}[{}]", tag_label(element), why.join(" ")),
    })
}

fn tag_label(element: &mb_page::dom::ElementData) -> String {
    let mut label = element.tag_name.clone();
    if let Some(id_attr) = element.attributes.get("id") {
        let _ = write!(label, "#{id_attr}");
    }
    if let Some(class) = element.attributes.get("class") {
        for c in class.split_whitespace().take(2) {
            let _ = write!(label, ".{c}");
        }
    }
    label
}

/// `commands` with every `ClipGroup` replaced by its contents.
pub(super) fn flatten_clips(commands: &[render::DisplayCommand]) -> Vec<render::DisplayCommand> {
    let mut out = Vec::with_capacity(commands.len());
    for command in commands {
        match command {
            render::DisplayCommand::ClipGroup(_, inner) => out.extend(flatten_clips(inner)),
            // Round 5 1c: the probe's frame is unscrolled (offset 0).
            render::DisplayCommand::ScrollGroup(_, inner)
            | render::DisplayCommand::PinGroup(_, inner) => out.extend(flatten_clips(inner)),
            other => out.push(other.clone()),
        }
    }
    out
}

/// Shortest wall time of `runs` runs of `f`, in ms (a measurement column).
pub(super) fn min_ms<T>(runs: usize, mut f: impl FnMut() -> T) -> f64 {
    (0..runs)
        .map(|_| {
            let started = Instant::now();
            std::hint::black_box(f());
            started.elapsed().as_secs_f64() * 1000.0
        })
        .fold(f64::INFINITY, f64::min)
}

/// Median wall time of three runs of `f`, in ms (a measurement column —
/// like `load_ms`, it varies run to run).
pub(super) fn median_ms<T>(mut f: impl FnMut() -> T) -> f64 {
    let mut times: Vec<f64> = (0..3)
        .map(|_| {
            let started = Instant::now();
            std::hint::black_box(f());
            started.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    times.sort_by(f64::total_cmp);
    times[1]
}

/// `rect` under `matrix` as its axis-aligned bounding box (page space —
/// the space the clip table and the agent's click target use).
fn page_rect(rect: Rect, matrix: Affine) -> Rect {
    if matrix.is_identity() {
        return rect;
    }
    let corners = [
        (rect.x, rect.y),
        (rect.x + rect.width, rect.y),
        (rect.x, rect.y + rect.height),
        (rect.x + rect.width, rect.y + rect.height),
    ]
    .map(|(x, y)| matrix.apply_point(x, y));
    let min_x = corners.iter().map(|c| c.0).fold(f32::INFINITY, f32::min);
    let min_y = corners.iter().map(|c| c.1).fold(f32::INFINITY, f32::min);
    let max_x = corners
        .iter()
        .map(|c| c.0)
        .fold(f32::NEG_INFINITY, f32::max);
    let max_y = corners
        .iter()
        .map(|c| c.1)
        .fold(f32::NEG_INFINITY, f32::max);
    Rect {
        x: min_x,
        y: min_y,
        width: max_x - min_x,
        height: max_y - min_y,
    }
}

fn area(rect: Rect) -> f32 {
    rect.width.max(0.0) * rect.height.max(0.0)
}

/// Each layout ancestor as `tag[display/position/float]`, for tracing
/// which layout path placed a box.
fn box_label(layout: &LayoutBox) -> String {
    let kind = match &layout.box_type {
        BoxType::BlockNode(_) => "B",
        BoxType::FlexNode(_) => "F",
        BoxType::GridNode(_) => "G",
        BoxType::TableNode(_) => "T",
        BoxType::AnonymousBlock => return "anon".into(),
    };
    let (BoxType::BlockNode(n)
    | BoxType::FlexNode(n)
    | BoxType::GridNode(n)
    | BoxType::TableNode(n)) = &layout.box_type
    else {
        unreachable!()
    };
    let tag = match &n.node_type {
        NodeType::Element(e) => e.tag_name.clone(),
        NodeType::Text(_) => "#text".into(),
        NodeType::Comment(_) => "#comment".into(),
        NodeType::DocumentFragment => "#document-fragment".into(),
    };
    let kw = |name: &str| match n.value(name) {
        Some(Value::Keyword(k)) => k.clone(),
        Some(_) => "?".into(),
        None => "-".into(),
    };
    format!(
        "{tag}:{kind}[{}/{}/{}]",
        kw("display"),
        kw("position"),
        kw("float")
    )
}

impl<'a> Walk<'a> {
    /// `matrix` = the paint walk's inherited transform: clips are in page
    /// space after axis-aligned transforms, so a text box is compared in
    /// the same space (a closed drawer moved off-screen by `translateX`).
    fn visit(&mut self, layout: &'a LayoutBox, ctx: &ClipContext, matrix: Affine) {
        let matrix = matrix.compose(render::transform_for(layout));
        let out = &mut *self.out;
        out.boxes += 1;
        let rect = layout.dimensions.content;
        let styled = match &layout.box_type {
            BoxType::BlockNode(n)
            | BoxType::FlexNode(n)
            | BoxType::GridNode(n)
            | BoxType::TableNode(n) => Some(n),
            BoxType::AnonymousBlock => None,
        };
        if rect.width > out.widest {
            out.widest = rect.width;
            out.widest_label = format!(
                "{:.0}px {}  width={:?} min-width={:?}\n    layout path: {} < {}",
                rect.width,
                styled.map_or_else(
                    || "(anonymous)".to_string(),
                    |n| ancestry(self.document, n.node_id, 3)
                ),
                styled.and_then(|n| n.value("width")),
                styled.and_then(|n| n.value("min-width")),
                box_label(layout),
                self.path
                    .iter()
                    .rev()
                    .take(6)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(" < ")
            );
            // Step 3 P: the width-source table, root → this box.
            let mut rows = Vec::with_capacity(self.boxes.len() + 1);
            let mut parent_width = None;
            for (depth, ancestor) in self.boxes.iter().copied().chain([layout]).enumerate() {
                rows.push(width_row(self.document, depth, ancestor, parent_width));
                parent_width = Some(ancestor.dimensions.content.width);
            }
            out.widest_rows = rows;
            out.widest_ws = styled.map_or_else(|| "-".into(), |n| keyword(n, "white-space"));
            out.widest_origin = self
                .boxes
                .iter()
                .copied()
                .chain([layout])
                .find(|b| b.dimensions.content.width > out.page_width + 0.5)
                .map(|b| {
                    let name = styled_of(b).map_or_else(
                        || "(anonymous)".to_string(),
                        |n| ancestry(self.document, n.node_id, 0),
                    );
                    format!("{name} {}", box_label(b))
                })
                .unwrap_or_else(|| "-".into());
        }
        // Step 3 P: boxes wider than the viewport, and where that starts.
        if rect.width > out.page_width + 0.5 {
            out.wide_boxes += 1;
            let parent = self.boxes.last().map(|p| p.dimensions.content.width);
            if parent.is_none_or(|w| w <= out.page_width + 0.5) {
                out.wide_origins += 1;
                if out.wide_origin_lines.len() < 20 {
                    let mut lines =
                        vec![width_row(self.document, self.boxes.len(), layout, parent)];
                    // Its first three children (what it holds), indented.
                    for child in layout.children.iter().take(3) {
                        lines.push(format!(
                            "      child {}",
                            width_row(self.document, self.boxes.len() + 1, child, Some(rect.width))
                        ));
                    }
                    out.wide_origin_lines.push(format!(
                        "{}\n    in {}",
                        lines.join("\n"),
                        styled.map_or_else(String::new, |n| ancestry(self.document, n.node_id, 4))
                    ));
                }
            }
        }
        // Step 3 P (3d): table cells with text that got no width.
        if let Some(node) = styled
            && let NodeType::Element(element) = &node.node_type
            && matches!(element.tag_name.as_str(), "td" | "th")
        {
            let d = &layout.dimensions;
            let border_width =
                d.content.width + d.padding.left + d.padding.right + d.border.left + d.border.right;
            if border_width < 0.5 && has_text(layout) {
                out.cells_zero_width += 1;
                if out.cells_zero_lines.len() < 40 {
                    out.cells_zero_lines.push(format!(
                        "{:.1}x{:.0} at ({:.0},{:.0})  {}",
                        border_width,
                        d.content.height,
                        d.content.x,
                        d.content.y,
                        ancestry(self.document, node.node_id, 3)
                    ));
                }
            }
        }
        // Step 3b: whether any box of each element survives its clip (the
        // agent's click target — page coordinates ∩ clip table).
        // A `::before`/`::after` box (compat round 5 4a) carries its host's
        // id: not one of the host's own boxes, and no DOM text.
        let own = styled.filter(|n| !n.is_generated());
        if let Some(node) = own
            && matches!(node.node_type, NodeType::Element(_))
        {
            let d = &layout.dimensions;
            let border = Rect {
                x: d.content.x - d.padding.left - d.border.left,
                y: d.content.y - d.padding.top - d.border.top,
                width: d.content.width
                    + d.padding.left
                    + d.padding.right
                    + d.border.left
                    + d.border.right,
                height: d.content.height
                    + d.padding.top
                    + d.padding.bottom
                    + d.border.top
                    + d.border.bottom,
            };
            let visible = self
                .clips
                .visible_rect(node.node_id, page_rect(border, matrix))
                .is_some();
            *out.element_visible.entry(node.node_id).or_default() |= visible;
        }
        if let Some(node) = own {
            if let NodeType::Text(text) = &node.node_type {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    let line_height = layout::line_height_px(node);
                    let lines = if line_height > 0.0 {
                        (rect.height / line_height).round().max(1.0)
                    } else {
                        1.0
                    };
                    let chars = trimmed.chars().count();
                    self.out.slivers_lines +=
                        usize::from(chars > 2 && rect.width / (chars as f32 / lines) < 3.0);
                    self.text_box(node.node_id, rect, trimmed, ctx, matrix);
                }
            } else if let NodeType::Element(element) = &node.node_type
                && matches!(element.tag_name.as_str(), "style" | "script" | "template")
            {
                out.unrendered.push(format!(
                    "{} display={:?}  in {}\n    layout path: {}",
                    element.tag_name,
                    node.value("display"),
                    ancestry(self.document, node.node_id, 3),
                    self.path
                        .iter()
                        .rev()
                        .take(6)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(" < ")
                ));
            } else if rect.x + rect.width < -1.0 || rect.y + rect.height < -1.0 {
                out.offscreen.push(format!(
                    "{:.0}x{:.0} at ({:.0},{:.0})  {}",
                    rect.width,
                    rect.height,
                    rect.x,
                    rect.y,
                    ancestry(self.document, node.node_id, 2)
                ));
            }
        }
        // What this box's own clip style means for its descendants.
        let inner = match styled.and_then(|node| clip_style(layout, node)) {
            Some(style) => ClipContext {
                sr: if style.sr {
                    Some(style.label.clone())
                } else {
                    ctx.sr.clone()
                },
                nearest: Some(style.label),
            },
            None => ctx.clone(),
        };
        self.path.push(box_label(layout));
        self.boxes.push(layout);
        for child in &layout.children {
            self.visit(child, &inner, matrix);
        }
        self.boxes.pop();
        self.path.pop();
    }

    fn text_box(
        &mut self,
        node: NodeId,
        rect: Rect,
        text: &str,
        ctx: &ClipContext,
        matrix: Affine,
    ) {
        let out = &mut *self.out;
        out.text_boxes += 1;
        // Under a rotation the clip table adds no clip of its own; compare
        // the untransformed box (only clips from above the rotation apply).
        let page_rect = if matrix.is_axis_aligned() {
            page_rect(rect, matrix)
        } else {
            rect
        };
        let visible = self.clips.visible_rect(node, page_rect);
        let sliver = text.chars().count() > 2 && rect.width / (text.chars().count() as f32) < 3.0;
        if sliver {
            out.slivers_in_clip += usize::from(ctx.nearest.is_some());
            out.slivers_in_sr += usize::from(ctx.sr.is_some());
            if visible.is_some() {
                out.slivers_painted += 1;
                out.slivers_sr_painted += usize::from(ctx.sr.is_some());
            }
            out.slivers.push(format!(
                "{:7.1}x{:<7.1} at ({:.0},{:.0})  {:?}  in {}  clip={}  painted={}",
                rect.width,
                rect.height,
                rect.x,
                rect.y,
                clip(text, 24),
                ancestry(self.document, node, 3),
                match (&ctx.sr, &ctx.nearest) {
                    (Some(sr), _) => format!("sr:{sr}"),
                    (None, Some(nearest)) => nearest.clone(),
                    (None, None) => "-".into(),
                },
                visible
                    .map(|v| format!("{:.0}x{:.0}", v.width, v.height))
                    .unwrap_or_else(|| "none".into())
            ));
        }
        if area(page_rect) <= 0.0 {
            return;
        }
        let off_page = page_rect.x >= out.page_width || page_rect.x + page_rect.width <= 0.0;
        match visible {
            None if ctx.sr.is_some() => out.text_hidden_sr += 1,
            None if off_page => out.text_hidden_offpage += 1,
            None => {
                *out.text_hidden_other_by_clip
                    .entry(
                        ctx.nearest
                            .clone()
                            .unwrap_or_else(|| "- (positioned ancestor rule)".into()),
                    )
                    .or_default() += 1;
                out.text_hidden_other.push(format!(
                    "{:.0}x{:.0} at ({:.0},{:.0})  {:?}  in {}  clip={}  clip rect={}",
                    rect.width,
                    rect.height,
                    rect.x,
                    rect.y,
                    clip(text, 40),
                    ancestry(self.document, node, 3),
                    ctx.nearest
                        .as_deref()
                        .unwrap_or("- (positioned ancestor rule)"),
                    self.clips
                        .clip_of(node)
                        .map(|c| format!(
                            "{:.0}x{:.0} at ({:.0},{:.0})",
                            c.width, c.height, c.x, c.y
                        ))
                        .unwrap_or_default()
                ));
            }
            // More than a pixel lost — sub-pixel rounding at a clip edge
            // isn't a cut.
            Some(v) if area(page_rect) - area(v) > 1.0 => {
                out.text_cut += 1;
                if out.text_cut_lines.len() < 100 {
                    out.text_cut_lines.push(format!(
                        "{:.0}x{:.0} at ({:.0},{:.0}) shows {:.0}x{:.0}  {:?}  in {}  clip={}",
                        page_rect.width,
                        page_rect.height,
                        page_rect.x,
                        page_rect.y,
                        v.width,
                        v.height,
                        clip(text, 30),
                        ancestry(self.document, node, 2),
                        ctx.nearest.as_deref().unwrap_or("-")
                    ));
                }
            }
            Some(_) => {}
        }
    }
}

/// Whether a box has a non-blank text box below it (one walk, stops at
/// the first).
fn has_text(layout: &LayoutBox) -> bool {
    let mut stack = vec![layout];
    while let Some(b) = stack.pop() {
        if let Some(n) = styled_of(b)
            && let NodeType::Text(text) = &n.node_type
            && !text.trim().is_empty()
        {
            return true;
        }
        stack.extend(b.children.iter());
    }
    false
}

/// `div.cls#id < span.x < …` for the node and a few ancestors.
pub(super) fn ancestry(document: &Document, mut id: NodeId, depth: usize) -> String {
    let mut parts = Vec::new();
    for _ in 0..=depth {
        let Some(node) = document.get(id) else {
            break;
        };
        if let NodeType::Element(element) = &node.node_type {
            let mut label = element.tag_name.clone();
            if let Some(id_attr) = element.attributes.get("id") {
                let _ = write!(label, "#{id_attr}");
            }
            if let Some(class) = element.attributes.get("class") {
                for c in class.split_whitespace().take(2) {
                    let _ = write!(label, ".{c}");
                }
            }
            parts.push(label);
        }
        match node.parent {
            Some(parent) => id = parent,
            None => break,
        }
    }
    parts.join(" < ")
}
