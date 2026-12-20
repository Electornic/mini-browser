// 10th survey (docs/compat-survey10.md): which web-platform APIs a page's
// own scripts name, next to what the engine has for each, and how many
// media / canvas / frame elements the page ends up with.
//
// Community, video and map sites mostly fail without a console error: a
// player asks `MediaSource` or `canPlayType` and shows "not supported", a
// map asks for a WebGL context and draws nothing, a blog puts its post in
// an `<iframe>`. The console classifier (`classify.rs`) can't see those, so
// this reads the scripts the cache actually served the page (`net::
// survey_stats().served` — external and module scripts, plus the document
// for its inline scripts) and counts plain substrings. A hit means "the
// code names it", not "it ran": minified bundles carry unused paths, and a
// name inside a string counts the same. Survey only — nothing in the
// browser reads it.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    fs,
    path::Path,
};

use mb_page::{
    dom::{Document, NodeId, NodeType},
    net::{self, RequestKind},
};

/// What the engine has for an API at the commit that added this list
/// (2a31ced). Changing the engine doesn't change this table — the doc's
/// table is the record; update both together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    /// Not defined at all.
    None,
    /// Defined, does nothing a page can use (`WebSocket` never opens,
    /// `canPlayType` always `""`, a 2D context draws nothing).
    Stub,
    /// Defined with a narrower behaviour (`Intl` is en-US only).
    Partial,
    /// Defined and working for what the corpus has needed.
    Yes,
}

impl Engine {
    fn as_str(self) -> &'static str {
        match self {
            Engine::None => "none",
            Engine::Stub => "stub",
            Engine::Partial => "partial",
            Engine::Yes => "yes",
        }
    }

    /// Counted in `api_refs10`: what the page names and can't have.
    fn missing(self) -> bool {
        matches!(self, Engine::None | Engine::Stub)
    }
}

/// `name, substrings (any matches), engine`. Substrings are case-sensitive
/// and chosen to survive minification (property names stay).
pub const APIS: &[(&str, &[&str], Engine)] = &[
    // video
    ("MediaSource", &["MediaSource"], Engine::None),
    ("canPlayType", &["canPlayType"], Engine::Stub),
    (
        "requestVideoFrameCallback",
        &["requestVideoFrameCallback"],
        Engine::None,
    ),
    ("RTCPeerConnection", &["RTCPeerConnection"], Engine::None),
    // drawing
    (
        "webgl",
        &[
            "\"webgl",
            "'webgl",
            "experimental-webgl",
            "WebGLRenderingContext",
            "WebGL2RenderingContext",
        ],
        Engine::None,
    ),
    (
        "canvas2d",
        &["getContext(\"2d\"", "getContext('2d'"],
        Engine::Stub,
    ),
    ("OffscreenCanvas", &["OffscreenCanvas"], Engine::None),
    ("createImageBitmap", &["createImageBitmap"], Engine::None),
    // threads / storage / network
    ("Worker", &["new Worker(", "SharedWorker"], Engine::None),
    ("serviceWorker", &["serviceWorker"], Engine::None),
    ("WebAssembly", &["WebAssembly"], Engine::None),
    ("indexedDB", &["indexedDB"], Engine::None),
    ("WebSocket", &["WebSocket"], Engine::Stub),
    ("EventSource", &["EventSource"], Engine::None),
    ("MessageChannel", &["MessageChannel"], Engine::None),
    ("BroadcastChannel", &["BroadcastChannel"], Engine::None),
    ("crypto.subtle", &[".subtle"], Engine::None),
    ("userAgentData", &["userAgentData"], Engine::None),
    (
        "requestIdleCallback",
        &["requestIdleCallback"],
        Engine::None,
    ),
    // frames
    (
        "iframe-document",
        &["contentWindow", "contentDocument"],
        Engine::None,
    ),
    // present (for scale)
    ("customElements", &["customElements"], Engine::Yes),
    ("attachShadow", &["attachShadow"], Engine::Yes),
    (
        "IntersectionObserver",
        &["IntersectionObserver"],
        Engine::Yes,
    ),
    ("ResizeObserver", &["ResizeObserver"], Engine::Yes),
    ("ReadableStream", &["getReader("], Engine::Partial),
    ("Intl", &["Intl."], Engine::Partial),
];

/// The scan of one page's served scripts.
#[derive(Debug, Default)]
pub struct ApiRefs {
    /// Bodies read (distinct cache entries: scripts + the document).
    pub bodies: usize,
    pub bytes: usize,
    /// Per API (index into [`APIS`]): bodies naming it, total hits, the
    /// first body's URL (no query).
    pub per_api: Vec<(usize, usize, String)>,
}

impl ApiRefs {
    /// `api_refs10`: the APIs named that the engine lacks or stubs, in
    /// table order.
    pub fn missing_names(&self) -> Vec<&'static str> {
        self.per_api
            .iter()
            .zip(APIS)
            .filter(|((files, _, _), (_, _, engine))| *files > 0 && engine.missing())
            .map(|(_, (name, _, _))| *name)
            .collect()
    }

    pub fn render(&self) -> String {
        let mut text = format!(
            "# 10th survey: APIs the page's scripts name (substring hits)\n\
             # scanned {} bodies, {} bytes (served scripts + the document)\n\
             api\tengine\tfiles\thits\tfirst_file\n",
            self.bodies, self.bytes
        );
        for ((files, hits, first), (name, _, engine)) in self.per_api.iter().zip(APIS) {
            let _ = writeln!(
                text,
                "{name}\t{}\t{files}\t{hits}\t{first}",
                engine.as_str()
            );
        }
        text
    }
}

/// Reads every distinct script / document entry the cache served this
/// process from `cache_dir` and counts [`APIS`]. `None` without a cache
/// (a probe run outside `MB_NET_CACHE` scans nothing).
pub fn scan_served(stats: &net::SurveyCacheStats, cache_dir: Option<&Path>) -> Option<ApiRefs> {
    let dir = cache_dir?;
    let mut refs = ApiRefs {
        per_api: vec![(0, 0, String::new()); APIS.len()],
        ..ApiRefs::default()
    };
    let mut seen = BTreeSet::new();
    for entry in &stats.served {
        if !matches!(entry.kind, RequestKind::Script | RequestKind::Document) {
            continue;
        }
        if !seen.insert(entry.key.clone()) {
            continue;
        }
        let Ok(bytes) = fs::read(dir.join(format!("{}.body", entry.key))) else {
            continue;
        };
        refs.bodies += 1;
        refs.bytes += bytes.len();
        let text = String::from_utf8_lossy(&bytes);
        for (slot, (_, needles, _)) in refs.per_api.iter_mut().zip(APIS) {
            let hits: usize = needles.iter().map(|n| text.matches(n).count()).sum();
            if hits > 0 {
                slot.0 += 1;
                slot.1 += hits;
                if slot.2.is_empty() {
                    slot.2 = without_query(&entry.url.to_string());
                }
            }
        }
    }
    Some(refs)
}

fn without_query(url: &str) -> String {
    url.split(['?', '#']).next().unwrap_or(url).to_string()
}

/// Media, drawing and frame elements in the final document (shadow trees
/// included, `<template>` contents not), and where its frames point.
#[derive(Debug, Default)]
pub struct Tags {
    pub counts: BTreeMap<&'static str, usize>,
    /// Shadow hosts reached.
    pub shadow_hosts: usize,
    /// `<iframe>`/`<frame>` `src` hosts: host → count (`(none)` without a
    /// `src`, `about:blank`, `(relative)`).
    pub frame_hosts: BTreeMap<String, usize>,
}

pub const TAGS: &[&str] = &[
    "video", "audio", "canvas", "iframe", "frame", "object", "embed", "noscript",
];

impl Tags {
    pub fn count(&self, tag: &str) -> usize {
        self.counts.get(tag).copied().unwrap_or(0)
    }

    /// `iframe_hosts10`: `host:count` by count, then name; at most 8.
    pub fn frame_hosts_column(&self) -> String {
        let mut hosts: Vec<_> = self.frame_hosts.iter().collect();
        hosts.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        hosts
            .iter()
            .take(8)
            .map(|(host, n)| format!("{host}:{n}"))
            .collect::<Vec<_>>()
            .join(",")
    }

    pub fn render(&self) -> String {
        let mut text = String::from("# 10th survey: elements in the final document\n");
        for tag in TAGS {
            let _ = writeln!(text, "{tag}\t{}", self.count(tag));
        }
        let _ = writeln!(text, "shadow_hosts\t{}", self.shadow_hosts);
        let _ = writeln!(text, "# frame src hosts");
        for (host, n) in &self.frame_hosts {
            let _ = writeln!(text, "{host}\t{n}");
        }
        text
    }
}

pub fn tags(document: &Document) -> Tags {
    let mut tags = Tags::default();
    let mut stack: Vec<NodeId> = document.roots().to_vec();
    while let Some(id) = stack.pop() {
        let Some(node) = document.get(id) else {
            continue;
        };
        if let NodeType::Element(element) = &node.node_type {
            let tag = element.tag_name.as_str();
            if let Some(name) = TAGS.iter().find(|t| **t == tag) {
                *tags.counts.entry(name).or_default() += 1;
            }
            if tag == "iframe" || tag == "frame" {
                let src = element
                    .attributes
                    .get("src")
                    .map(|s| s.trim())
                    .unwrap_or("");
                *tags.frame_hosts.entry(frame_host(src)).or_default() += 1;
            }
            if let Some(shadow) = document.shadow_root(id) {
                tags.shadow_hosts += 1;
                stack.push(shadow.root);
            }
        }
        stack.extend(node.children.iter().copied());
    }
    tags
}

pub fn frame_host(src: &str) -> String {
    if src.is_empty() {
        return "(none)".into();
    }
    if src.starts_with("about:") || src.starts_with("javascript:") || src.starts_with("data:") {
        return src.split([':', ',']).next().unwrap_or(src).to_string() + ":";
    }
    let rest = src
        .strip_prefix("https://")
        .or_else(|| src.strip_prefix("http://"))
        .or_else(|| src.strip_prefix("//"));
    match rest {
        Some(rest) => rest
            .split(['/', '?', '#'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase(),
        None => "(relative)".into(),
    }
}
