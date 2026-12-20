// Synthetic restyle bench (compat round 8 0c): the two shapes round 8 is
// for, built in memory so it runs anywhere — no corpus cache, no network.
//
//   cargo run --release -p mb-shell --example restyle_bench -- [PAGE…]
//
// PAGE is one of
//   toc        — a long article and a fixed-width sidebar table of contents;
//                a `scroll` handler moves `class="active"` (bold) between
//                the contents' items and sets a class on <body> — enwiki's
//                shape (docs/compat-round7.md 4단계 "못 맞춘 것").
//   toc-paint  — the same with a colour-only highlight (paint only).
//   search     — a search field; each key flips the search group's class
//                `add` → `add on` and back, and writes a few values that
//                don't change — daum's shape.
// (default: all three.)
//
// Each page is scrolled (toc) or typed into (search) like `frame_replay`
// does, frame after frame with no sleeping. The report counts how each
// frame got its view (`whole` / `value` / `reused` — the state's
// `last_view_report`) and splits the whole builds into their passes.
// MB_VIEW_DIFF=1 adds what the rebuilds changed (restyled boxes and
// whether they were paint-only, moved boxes). MB_INCREMENTAL_CHECK=1
// checks every fast-path frame against a whole build. Times are wall
// clock, for a person to read; the paths are what tests assert.

use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

use mb_page::input::WindowInput;
use mb_page::state::{BrowserState, ViewPath, install_fonts};

const WIDTH: usize = 1280;
const HEIGHT: usize = 800;

fn main() {
    // Shaped text, as the window and `frame_replay` measure it: without a
    // font system, layout falls back to its toy text measure (no line
    // breaking, bold as wide as regular).
    install_fonts(&[]);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let pages: Vec<&str> = if args.is_empty() {
        vec!["toc", "toc-paint", "search"]
    } else {
        args.iter().map(String::as_str).collect()
    };
    for page in pages {
        match page {
            "toc" => run_scroll("toc", &toc_page(true)),
            "toc-paint" => run_scroll("toc-paint", &toc_page(false)),
            "search" => run_typing("search", &search_page()),
            other => eprintln!("unknown page {other:?} (toc, toc-paint, search)"),
        }
    }
}

struct Frame {
    ms: f64,
    path: Option<ViewPath>,
    cause: Option<mb_page::state::MissCause>,
    times: Option<mb_page::view::BuildTimes>,
    paint_only: Option<bool>,
    /// A partial layout would have given this rebuild's layout (round 8
    /// 4단계 — `Boundaries::would_hold`), and at which boxes.
    partial_layout: Option<(bool, Vec<String>)>,
    check_failed: bool,
    /// How a style pass started from the last one went (round 8 3단계).
    restyle: Option<mb_page::style::Restyle>,
    /// Freeing the view the frame's rebuild let go of, after the frame
    /// (round 8 1d — not in `ms`, as the shell frees it once presented).
    freed_ms: Option<f64>,
}

struct Bench {
    browser: BrowserState,
    frames: Vec<Frame>,
}

impl Bench {
    fn new(html: &str) -> Self {
        let mut browser = BrowserState::new(
            "about:blank".into(),
            html.into(),
            String::new(),
            HashMap::new(),
            Vec::new(),
            HashMap::new(),
            None,
            "",
        );
        browser.set_progressive_load(true);
        Self {
            browser,
            frames: Vec::new(),
        }
    }

    fn frame(&mut self, input: WindowInput) {
        let started = Instant::now();
        let _ = self.browser.display_scene(WIDTH, HEIGHT, &input);
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        let freed_ms = self.browser.take_retired_view().map(|retired| {
            let freeing = Instant::now();
            drop(retired);
            freeing.elapsed().as_secs_f64() * 1000.0
        });
        let report = self.browser.last_view_report();
        self.frames.push(Frame {
            ms,
            path: report.path,
            cause: report.cause,
            times: report.times,
            paint_only: report.changes.as_ref().map(|c| c.paint_only()),
            partial_layout: report
                .changes
                .as_ref()
                .filter(|c| !c.paint_only())
                .map(|c| {
                    let at = c
                        .boundaries
                        .boundaries
                        .iter()
                        .map(|key| self.browser.node_label(key.node))
                        .collect();
                    (c.boundaries.would_hold(), at)
                }),
            check_failed: matches!(report.check, Some(Err(_))),
            restyle: report.restyle,
            freed_ms,
        });
    }

    fn report(&self, name: &str, skip: usize) {
        let frames = &self.frames[skip.min(self.frames.len())..];
        let mut by_path: BTreeMap<String, Vec<f64>> = BTreeMap::new();
        for f in frames {
            let mut key = f.path.map_or("none", ViewPath::name).to_string();
            if let Some(cause) = f.cause {
                key.push('/');
                key.push_str(cause.name());
            }
            by_path.entry(key).or_default().push(f.ms);
        }
        println!(
            "{name}: {} frames (path/why the cache missed)",
            frames.len()
        );
        for (path, mut times) in by_path {
            times.sort_by(f64::total_cmp);
            println!(
                "  {path:<20} {:>4} frames  median {:>7.1} ms  max {:>7.1} ms  sum {:>8.0} ms",
                times.len(),
                times[times.len() / 2],
                times[times.len() - 1],
                times.iter().fold(0.0, |a, b| a + b)
            );
        }
        let wholes: Vec<mb_page::view::BuildTimes> =
            frames.iter().filter_map(|f| f.times).collect();
        if !wholes.is_empty() {
            let mid = |pick: fn(&mb_page::view::BuildTimes) -> f64| {
                let mut v: Vec<f64> = wholes.iter().map(pick).collect();
                v.sort_by(f64::total_cmp);
                v[v.len() / 2]
            };
            println!(
                "  whole builds, medians: style {:.1} + layout {:.1} + tables {:.1} + paint {:.1} + links {:.1} ms",
                mid(|t| t.style_ms),
                mid(|t| t.layout_ms),
                mid(|t| t.tables_ms),
                mid(|t| t.paint_ms),
                mid(|t| t.links_ms)
            );
        }
        let diffs: Vec<bool> = frames.iter().filter_map(|f| f.paint_only).collect();
        if !diffs.is_empty() {
            println!(
                "  rebuilds that changed paint only: {} of {}",
                diffs.iter().filter(|&&p| p).count(),
                diffs.len()
            );
        }
        let mut freed: Vec<f64> = frames.iter().filter_map(|f| f.freed_ms).collect();
        if !freed.is_empty() {
            freed.sort_by(f64::total_cmp);
            println!(
                "  freed after the frame (1d, not in the times above): {} frames, median {:.1} ms",
                freed.len(),
                freed[freed.len() / 2]
            );
        }
        let layouts: Vec<&(bool, Vec<String>)> = frames
            .iter()
            .filter_map(|f| f.partial_layout.as_ref())
            .collect();
        if !layouts.is_empty() {
            let mut at: BTreeMap<&str, usize> = BTreeMap::new();
            for (_, boxes) in &layouts {
                for b in boxes {
                    *at.entry(b).or_default() += 1;
                }
            }
            println!(
                "  layout rebuilds a partial layout would have held: {} of {} (boundaries: {})",
                layouts.iter().filter(|(holds, _)| *holds).count(),
                layouts.len(),
                at.iter()
                    .map(|(b, n)| format!("{b} {n}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        let restyles: Vec<mb_page::style::Restyle> =
            frames.iter().filter_map(|f| f.restyle).collect();
        if !restyles.is_empty() {
            let mut whole: BTreeMap<&str, usize> = BTreeMap::new();
            for r in &restyles {
                if let mb_page::style::Restyle::Whole(why) = r {
                    *whole.entry(why).or_default() += 1;
                }
            }
            println!(
                "  partial style (round 8 3단계): {} of {}{}",
                restyles.iter().filter(|r| r.is_partial()).count(),
                restyles.len(),
                if whole.is_empty() {
                    String::new()
                } else {
                    format!(
                        ", whole: {}",
                        whole
                            .iter()
                            .map(|(w, n)| format!("{w} {n}"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                }
            );
        }
        let failed = frames.iter().filter(|f| f.check_failed).count();
        if failed > 0 {
            println!("  SAMENESS CHECK FAILED on {failed} frames");
        }
        let stats = self.browser.incremental_stats();
        if std::env::var_os("MB_INCREMENTAL_CHECK").is_some() {
            println!(
                "  sameness check: {} fast frames, {} checked, {} differed{}",
                stats.fast_frames,
                stats.checked,
                stats.differed,
                if stats.fast_frames == 0 {
                    " (no fast frame — nothing measured)"
                } else {
                    ""
                }
            );
        }
        let spikes: Vec<f64> = frames
            .iter()
            .map(|f| f.ms)
            .filter(|&ms| ms > 50.0)
            .collect();
        println!(
            "  frames over 50 ms: {} (sum {:.0} ms)\n",
            spikes.len(),
            spikes.iter().fold(0.0, |a, b| a + b)
        );
    }
}

fn run_scroll(name: &str, html: &str) {
    let mut bench = Bench::new(html);
    let pointer = Some((WIDTH as f32 / 2.0, HEIGHT as f32 / 2.0));
    for _ in 0..3 {
        bench.frame(WindowInput {
            mouse_position: pointer,
            ..WindowInput::default()
        });
    }
    let opened = bench.frames.len();
    for (frames, lines) in [(90, -2.5f32), (45, 5.0)] {
        for _ in 0..frames {
            bench.frame(WindowInput {
                mouse_position: pointer,
                scroll_y: lines,
                ..WindowInput::default()
            });
            // The page's handlers run on the frame after the scroll.
            bench.frame(WindowInput {
                mouse_position: pointer,
                ..WindowInput::default()
            });
        }
    }
    bench.report(name, opened);
}

fn run_typing(name: &str, html: &str) {
    let mut bench = Bench::new(html);
    bench.frame(WindowInput::default());
    bench.browser.address_bar_focused = false;
    bench
        .browser
        .js
        .execute("document.getElementById('q').focus()")
        .expect("focus the field");
    bench.frame(WindowInput::default());
    let opened = bench.frames.len();
    for ch in "restyle bench".chars() {
        bench.frame(WindowInput {
            typed: ch.to_string(),
            ..WindowInput::default()
        });
        // The page's timers (the group's class going back) run here.
        std::thread::sleep(std::time::Duration::from_millis(2));
        bench.frame(WindowInput::default());
    }
    bench.report(name, opened);
}

const WORDS: &[&str] = &[
    "the",
    "browser",
    "lays",
    "out",
    "every",
    "box",
    "again",
    "when",
    "one",
    "class",
    "changes",
    "which",
    "costs",
    "time",
    "on",
    "long",
    "pages",
    "with",
    "many",
    "paragraphs",
    "and",
    "links",
];

fn sentence(seed: usize, words: usize) -> String {
    (0..words)
        .map(|i| WORDS[(seed * 7 + i * 13) % WORDS.len()])
        .collect::<Vec<_>>()
        .join(" ")
}

/// enwiki's shape: a header, a fixed-width sticky contents sidebar and a
/// long article; scrolling moves the contents' highlight (`bold` = it
/// changes line widths, so layout; otherwise colour only).
fn toc_page(bold: bool) -> String {
    const SECTIONS: usize = 60;
    let mut toc = String::new();
    let mut body = String::new();
    for s in 0..SECTIONS {
        toc.push_str(&format!(
            r##"<li id="toc-{s}" class="toc-item"><a href="#s{s}"><span class="toc-text">{} {s}</span></a></li>"##,
            sentence(s, 3)
        ));
        body.push_str(&format!(
            r##"<section id="s{s}"><h2>{}</h2>"##,
            sentence(s, 4)
        ));
        for p in 0..6 {
            body.push_str(&format!(
                r##"<p>{} <a href="#s{s}">{}</a> {}.</p>"##,
                sentence(s * 10 + p, 30),
                sentence(p, 2),
                sentence(s + p, 25)
            ));
        }
        body.push_str("</section>");
    }
    let highlight = if bold {
        "font-weight: bold; color: #202122"
    } else {
        "color: #202122"
    };
    format!(
        r#"<!doctype html><html><head><style>
body {{ margin: 0; font: 14px sans-serif; color: #202122 }}
header {{ height: 50px; background: #f8f9fa; border-bottom: 1px solid #a2a9b1 }}
body.scrolled header {{ box-shadow: 0 2px 4px rgba(0, 0, 0, 0.2) }}
.page {{ display: flex }}
nav {{ width: 240px; flex: none; position: sticky; top: 0; height: 700px; overflow: auto }}
nav ul {{ list-style: none; margin: 0; padding: 0 8px }}
.toc-item a {{ color: #36c; text-decoration: none }}
.toc-item.active > a {{ {highlight} }}
main {{ flex: 1; padding: 0 24px }}
</style></head><body>
<header>Article</header>
<div class="page"><nav><ul>{toc}</ul></nav><main>{body}</main></div>
<script>
var sections = Array.prototype.slice.call(document.querySelectorAll('section'));
var current = null;
window.addEventListener('scroll', function () {{
  document.body.classList.toggle('scrolled', window.scrollY > 0);
  var y = window.scrollY + 60, at = sections[0];
  for (var i = 0; i < sections.length; i++) {{
    if (sections[i].offsetTop <= y) at = sections[i]; else break;
  }}
  var item = document.getElementById('toc-' + at.id.slice(1));
  if (item !== current) {{
    if (current) current.classList.remove('active');
    item.classList.add('active');
    current = item;
  }}
}});
</script></body></html>"#
    )
}

/// daum's shape: a search field over a long page; each key adds `on` to
/// the search group and takes it off again on a timer, and writes values
/// that are already there.
fn search_page() -> String {
    let mut list = String::new();
    for i in 0..400 {
        list.push_str(&format!(
            r#"<li><a href="/n{i}">{}</a><span class="meta">{}</span></li>"#,
            sentence(i, 8),
            sentence(i + 3, 3)
        ));
    }
    format!(
        r#"<!doctype html><html><head><style>
body {{ margin: 0; font: 14px sans-serif }}
.group {{ margin: 20px auto; width: 560px; border: 2px solid #ccc; border-radius: 24px }}
.group.on {{ border-color: #3c6cf0 }}
#q {{ width: 480px; height: 40px; border: 0; padding: 0 16px }}
#reset {{ display: none }}
.suggest {{ display: none }}
ul {{ columns: 2; width: 1000px; margin: 0 auto }}
</style></head><body>
<div class="group add"><input id="q"><button id="reset">x</button></div>
<div class="suggest-holder suggest"></div>
<ul>{list}</ul>
<script>
var group = document.querySelector('.group'), q = document.getElementById('q');
var reset = document.getElementById('reset'), holder = document.querySelector('.suggest-holder');
q.addEventListener('input', function () {{
  group.className = 'group add on';
  setTimeout(function () {{ group.className = 'group add'; }}, 0);
  for (var i = 0; i < 4; i++) reset.style.display = 'none';
  holder.className = holder.className;
  holder.setAttribute('class', 'suggest-holder suggest');
}});
</script></body></html>"#
    )
}
