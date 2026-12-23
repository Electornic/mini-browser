// Real-site compatibility probe (docs/compat-survey.md, docs/compat-round3.md 0.2).
//
//   MB_NET_CACHE=$PWD/compat-cache/net cargo run --release -p mb-agent \
//       --example compat_probe -- URL OUT_DIR ["role:name;role:name…"]
//
// Normally driven by scripts/compat-corpus.sh. Loads URL the way an agent
// would (AgentBrowser::navigate, system fonts), then writes to OUT_DIR:
//   observation.txt  what the agent sees (viewport observation + whole page)
//   elements.txt     one `role<TAB>name` line per element (whole page, no
//                    ids) — diff two runs to see what appeared/disappeared
//   console.txt      every console message of the load
//   css.txt          what the stylesheet parser dropped, by reason and
//                    origin (ours / browser-too), and parsed properties
//                    nothing downstream reads
//   layout.txt       layout anomalies (text squeezed into slivers, big empty
//                    boxes, boxes pushed off-page)
//   summary.txt      the headline numbers
//   summary.tsv      the same, machine-readable: a header line + one row
//   shadow.txt       round 6 P5: mdn's frozen shadow controls, found /
//                    reached / reacts (only for the list's host)
//   uncaught.tsv     round 6 P2: each uncaught exception's script (the one
//                    running, or for a callback the one that registered
//                    it) and console line
//   shadow7.txt      round 7 0f: shadow.txt for the round-7 mdn list (a
//                    text field taking focus counts as reacting)
//   overlap.txt      round 7 0c: pairs of painted text boxes that overlap,
//                    by kind (size0 / dup / stack / other), every pair
//                    listed
//   fonts.txt        docs/font-family.md: the page's @font-face rules, and
//                    how much text each kind of `font-family` name covers
//
// The optional third argument is the site's expected controls from
// scripts/compat-sites.tsv; each `role:substring` must match some element
// (role exactly, name case-insensitively contains the substring;
// `role:a|b` accepts either, for sites that pick a language by IP).
// `compat_probe --header` prints the summary.tsv header and exits.
//
// Always run it with MB_NET_CACHE (see crates/mb-page/src/net/cache.rs)
// so the site is fetched once, and keep OUT_DIR out of the repo: it holds
// third-party text.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[allow(dead_code)] // shared with tests/compat_classify.rs
#[path = "compat_support/classify.rs"]
mod classify;
#[allow(dead_code)] // shared with tests/compat_refetch_filter.rs
#[path = "compat_support/refetch_filter.rs"]
mod refetch_filter;
// Step 4 P (N5): the `:defined` what-if — runs last, mutates the page.
#[path = "compat_support/css_report.rs"]
mod css_report;
#[path = "compat_support/defined_probe.rs"]
mod defined_probe;
#[path = "compat_support/layout_anomalies.rs"]
mod layout_anomalies;
#[path = "compat_support/reachability.rs"]
mod reachability;
// Round 6 P5: mdn's shadow controls — the clicks run last.
#[path = "compat_support/shadow_probe.rs"]
mod shadow_probe;
// Round 7 0c: overlapping painted text.
#[path = "compat_support/overlap.rs"]
mod overlap;
// 10th survey: APIs the page's scripts name, media/frame elements.
#[path = "compat_support/platform_refs.rs"]
mod platform_refs;
// The names the page's text asks for (docs/font-family.md).
#[allow(dead_code)] // shared with tests/compat_fonts.rs
#[path = "compat_support/fonts.rs"]
mod fonts;
use css_report::*;
use layout_anomalies::*;
use reachability::*;

use mb_agent::reach::{self, InterceptCause, Reach, ReachContext};
use mb_agent::{AgentBrowser, AgentConfig, ClockMode, Observation};
use mb_page::{
    css::{self, DropReason, Origin, Value, properties},
    dom::{Document, NodeId, NodeType},
    js,
    layout::{self, BoxType, ClipTable, LayoutBox, Rect},
    net,
    render::{self, Affine},
    style,
};

fn main() {
    let mut args = std::env::args().skip(1);
    let usage = "usage: compat_probe URL OUT_DIR [\"role:name;…\"]";
    let url = args.next().expect(usage);
    if url == "--header" {
        let mut row = Row::default();
        push_columns(&mut row, None);
        print!("{}", row.render().lines().next().unwrap_or_default());
        println!();
        return;
    }
    if url == "--classify" {
        // P4 post-processing of a saved run: `--classify DIR` prints the
        // js columns (header + row) for DIR/console.txt.
        let dir = PathBuf::from(args.next().expect("usage: compat_probe --classify DIR"));
        let console = fs::read_to_string(dir.join("console.txt")).unwrap_or_default();
        let verdict = classify::classify_console(&console, &api_list());
        let verdict5 = classify::classify_console(&console, &api_list5());
        let verdict6 = classify::classify_console(&console, &api_list6());
        let mut row = Row::default();
        push_js_columns(&mut row, Some(&verdict));
        push_js_columns5(&mut row, Some(&verdict5));
        // Round 6 P4 re-classification of an old label (its script
        // attribution needs a run — not here).
        row.push("js_first_err6", &verdict6.first_blocker());
        row.push("js_api_any6", &verdict6.any_missing_api.join(","));
        print!("{}", row.render());
        return;
    }
    if url == "--refetch-list" {
        // N6 (step 0 S): `--refetch-list NAME DOCUMENT_HOST MISSES.TSV`
        // prints the list-file lines and a `#skipped` line.
        let usage = "usage: compat_probe --refetch-list NAME DOCUMENT_HOST MISSES.TSV";
        let name = args.next().expect(usage);
        let host = args.next().expect(usage);
        let misses = fs::read_to_string(args.next().expect(usage)).unwrap_or_default();
        let (lines, skipped) =
            refetch_filter::refetch_lines(&name, &host, &refetch_filter::parse_misses(&misses));
        for line in lines {
            println!("{line}");
        }
        println!("#skipped\t{name}\t{skipped}");
        return;
    }
    let out = PathBuf::from(args.next().expect(usage));
    let expected = parse_expected(&args.next().unwrap_or_default());
    fs::create_dir_all(&out).expect("create OUT_DIR");

    let mut browser = AgentBrowser::new(AgentConfig {
        system_fonts: true,
        clock: ClockMode::Virtual,
        settle_timeout: Duration::from_secs(20),
        ..AgentConfig::default()
    });
    let started = Instant::now();
    // `probe::navigate` (MB_PROFILE) closes the load in stderr —
    // scripts/profile-corpus.py counts the spans up to it (5.5 stage 6).
    let navigated = mb_page::profile::time_block("probe::navigate", || browser.navigate(&url));
    let viewport = match navigated {
        Ok(observation) => observation,
        Err(error) => {
            // Not a page load failure (those show the error page): the URL
            // or the agent refused. Still a nav-fail for the corpus.
            eprintln!("navigate failed: {error:?}");
            let mut row = Row::default();
            push_columns(&mut row, None);
            row.values[0] = one_line(&url);
            row.values[1] = "nav-fail".into();
            write(&out, "summary.tsv", &row.render());
            std::process::exit(1);
        }
    };
    let load_ms = started.elapsed().as_millis();
    let whole = browser.full_snapshot();
    let mut observation = String::new();
    let _ = writeln!(
        observation,
        "=== viewport observation ===\n{}",
        viewport.to_text()
    );
    let _ = writeln!(observation, "\n=== whole page ===\n{}", whole.to_text());
    write(&out, "observation.txt", &observation);
    write(&out, "elements.txt", &element_lines(&whole));
    let mut console = String::new();
    for message in &viewport.console {
        let _ = writeln!(console, "{}\t{}", message.level, one_line(&message.text));
    }
    write(&out, "console.txt", &console);

    let state = browser.state();
    // A failed document load commits the canned error page, which has no URL.
    let document = state.parsed_document.borrow();
    // Read from the DOM, not the observation: the error page's text is
    // what says why (`http status 403`), whether or not it renders.
    let load_error = state.current_url.is_none().then(|| dom_text(&document));
    let inline_css = inline_style_text(&document, &state.js);
    let media_ctx = (
        browser.config().viewport_width as f32,
        browser.config().viewport_height as f32,
    );
    // One more style pass, the same one the last frame ran (default
    // interaction state), this time with the computed-value-time report:
    // IACVT and keyword fallbacks only exist after substitution.
    let style_report = document.roots().last().map(|&root| {
        style::style_tree_with_report(
            &document,
            root,
            &state.parsed_stylesheets,
            style::InteractionState::default(),
            &css::media::MediaContext::new(media_ctx.0, media_ctx.1),
        )
        .1
    });
    // Step 4: the browser's own style pass (no report), min of five — the
    // F4 measurement, now a column.
    let style_ms = document.roots().last().map_or(0.0, |&root| {
        min_ms(5, || {
            style::style_tree_with_state(
                &document,
                root,
                &state.parsed_stylesheets,
                style::InteractionState::default(),
                &css::media::MediaContext::new(media_ctx.0, media_ctx.1),
            )
        })
    });
    // Step 3 P: style + layout of the same frame, min of five (the
    // `[mb-budget]` span minus paint) — the 3단계 ×1.2 timing criterion.
    let viewport_height = browser.config().viewport_height as f32;
    let style_layout_ms = document.roots().last().map_or(0.0, |&root| {
        min_ms(5, || {
            let styled = style::style_tree_with_state(
                &document,
                root,
                &state.parsed_stylesheets,
                style::InteractionState::default(),
                &css::media::MediaContext::new(media_ctx.0, media_ctx.1),
            );
            // By value, as `build_document_view` does (compat round 6 3a —
            // layout fixes the owned tree up in place).
            layout::layout_tree_with_viewport(styled, media_ctx.0, Some(viewport_height))
        })
    });
    // Step 3 P (3a): rendered elements whose computed `display` is
    // `contents` (outside `display: none` subtrees).
    let (display_contents, font_lists) =
        document
            .roots()
            .last()
            .map_or_else(Default::default, |&root| {
                let styled = style::style_tree_with_state(
                    &document,
                    root,
                    &state.parsed_stylesheets,
                    style::InteractionState::default(),
                    &css::media::MediaContext::new(media_ctx.0, media_ctx.1),
                );
                (
                    count_display_contents(&styled),
                    fonts::text_by_list(&styled),
                )
            });
    // Not of the engine's own error page.
    if load_error.is_none() {
        write(
            &out,
            "fonts.txt",
            &font_report(state, &inline_css, &font_lists),
        );
    }
    let mut css_report = css_drops(
        &state.stylesheet,
        &inline_css,
        media_ctx,
        &style_report.unwrap_or_default(),
        &style_attribute_vars(&document),
    );
    css_report.counts.media_attr_sheets = media_attr_sheets(&document);
    css_report.counts.style_ms = style_ms;
    write(&out, "css.txt", &css_report.text);

    let view = state.current_view().expect("a laid-out view");
    // Round 7 0c: on the page's own display list, as laid out now.
    let text_overlap = overlap::text_overlap(&view.commands);
    write(&out, "overlap.txt", &text_overlap.text);
    let mut anomalies = Anomalies {
        page_width: browser.config().viewport_width as f32,
        ..Anomalies::default()
    };
    // The same per-box clip table paint, hit testing and the agent's click
    // target read (step 3) — computed here from the frame's layout.
    let clips = layout::compute_clips(&view.layout_root);
    anomalies.clip_boxes = clips.len();
    walk_layout(&view.layout_root, &document, &clips, &mut anomalies);
    anomalies.elements_clipped_out = whole
        .elements
        .iter()
        .filter(|e| anomalies.element_visible.get(&e.id) == Some(&false))
        .map(|e| format!("{}\t{}", e.role, one_line(&e.name)))
        .collect();
    // Step 3: the cost of the scissor — rasterise the first viewport of the
    // frame's list as is and with every `ClipGroup` flattened (what an
    // unclipped engine would paint), median of three each.
    let (width, height) = (
        browser.config().viewport_width,
        browser.config().viewport_height,
    );
    let mut groups = 0;
    render::walk_commands(&view.commands, &mut |c| {
        groups += usize::from(matches!(c, render::DisplayCommand::ClipGroup(..)));
    });
    anomalies.clip_groups = groups;
    let flat = flatten_clips(&view.commands);
    anomalies.raster_ms = median_ms(|| render::rasterize(&view.commands, width, height));
    anomalies.raster_unclipped_ms = median_ms(|| render::rasterize(&flat, width, height));
    let page_width = browser.config().viewport_width as f32;
    write(&out, "layout.txt", &anomalies.render(page_width));

    // Round 4 step 0: what the agent sees but can't click the Chrome way
    // (P1/P2), keyed for label-to-label diffs.
    let reach_ctx = ReachContext::new(
        &document,
        &view,
        reach::Viewport {
            width: browser.config().viewport_width as f32,
            height: browser.config().viewport_height as f32,
        },
        state.scroll_offset,
    );
    let media = css::media::MediaContext::new(media_ctx.0, media_ctx.1);
    let reachability = reachability(&document, &whole, &reach_ctx, &|element, hider| {
        revealed_by(&document, &state.parsed_stylesheets, &media, element, hider)
    });
    write(&out, "unreachable.txt", &reachability.unreachable);
    write(&out, "element_keys.txt", &reachability.keys);
    // Round 6 P5: (i)/(ii) on the page as loaded; (iii) at the end.
    let shadow_list =
        shadow_probe::ShadowList::parse(include_str!("../../../scripts/compat-shadow-mdn.tsv"));
    let shadow_seen = shadow_list
        .applies_to(&url)
        .then(|| shadow_probe::found_and_reached(&shadow_list, &whole, &reach_ctx));
    // Round 7 0f: the round-7 list, same steps.
    let shadow_list7 =
        shadow_probe::ShadowList::parse(include_str!("../../../scripts/compat-shadow-mdn-r7.tsv"));
    let shadow_seen7 = shadow_list7
        .applies_to(&url)
        .then(|| shadow_probe::found_and_reached(&shadow_list7, &whole, &reach_ctx));

    let cache = net::survey_stats();
    // 10th survey (docs/compat-survey10.md): the served scripts' API names
    // and the final document's media / frame elements.
    let cache_dir = std::env::var_os("MB_NET_CACHE").map(PathBuf::from);
    let round10 = Round10 {
        refs: platform_refs::scan_served(&cache, cache_dir.as_deref()),
        tags: platform_refs::tags(&document),
    };
    if let Some(refs) = &round10.refs {
        write(&out, "apis10.txt", &refs.render());
    }
    write(&out, "tags10.txt", &round10.tags.render());
    let console_errors = viewport
        .console
        .iter()
        .filter(|m| m.level == "error")
        .count();
    let script_errors = viewport
        .console
        .iter()
        .filter(|m| m.text.starts_with("Uncaught"))
        .count();
    let (found, missing) = match_expected(&expected, &whole);
    let js_verdict = classify::classify_console(&console, &api_list());
    // Round 5 P4: the same console under the new list (`js_api_*5`).
    let js_verdict5 = classify::classify_console(&console, &api_list5());
    // Round 6 P2/P4: the round-6 list, and which script the first
    // uncaught exception belongs to (the runtime's side list — the
    // console line doesn't say).
    let uncaught = js::uncaught_survey();
    let mut round6 = Round6 {
        js: classify::classify_console(&console, &api_list6()),
        first_err_src: first_error_script(&console, &uncaught),
        shadow: shadow_probe::ShadowControls::default(),
        dom_nodes: document.live_node_count(),
    };
    write(&out, "uncaught.tsv", &uncaught_lines(&uncaught));
    // Round 5 P5: what step 1a's closed `<details>` will take away.
    let details = closed_details(&document, &whole);
    let scripts = js::script_survey_stats();
    // Sorted: subresources are fetched in parallel, so the order of the
    // misses changes run to run (two labels' files should diff cleanly).
    let mut miss_lines: Vec<String> = cache
        .misses
        .iter()
        .map(|miss| {
            format!(
                "{}\t{}\t{}\n",
                miss.kind.as_str(),
                miss.url.host,
                one_line(&miss.url.to_string())
            )
        })
        .collect();
    miss_lines.sort();
    let misses = miss_lines.concat();
    write(&out, "misses.tsv", &misses);
    let result = match &load_error {
        Some(text) if is_blocked(text) => "blocked",
        Some(_) => "nav-fail",
        None if viewport.settled == Some(false) => "settle-timeout",
        None if !cache.offline_misses.is_empty() => "ok*",
        None => "ok",
    };

    let mut summary = String::new();
    let _ = writeln!(summary, "url: {url}");
    let _ = writeln!(summary, "result: {result} ({load_ms} ms)");
    if let Some(text) = &load_error {
        let _ = writeln!(summary, "load error page: {}", clip(text, 200));
    }
    let _ = writeln!(
        summary,
        "final: {:?}",
        state.current_url.as_ref().map(|u| u.to_string())
    );
    let _ = writeln!(
        summary,
        "css bytes: external {} / inline {}",
        state.stylesheet.len(),
        inline_css.len()
    );
    let _ = writeln!(summary, "{}", css_report.headline);
    let images = image_stats(&document);
    let _ = writeln!(
        summary,
        "images: {} <img> ({} with src, {} lazy-only data-src/srcset, {} data: URIs) / {} decoded total (incl. CSS)",
        images.0,
        images.1,
        images.2,
        images.3,
        state.images.len()
    );
    let _ = writeln!(
        summary,
        "observation: {} elements (whole page), {} in viewport, {} text blocks, console {} ({} errors, {} uncaught)",
        whole.total_elements,
        viewport.elements.len(),
        whole.text.len(),
        viewport.console.len(),
        console_errors,
        script_errors
    );
    for message in viewport
        .console
        .iter()
        .filter(|m| m.level == "error")
        .take(10)
    {
        let _ = writeln!(
            summary,
            "  console.{}: {}",
            message.level,
            clip(&message.text, 200)
        );
    }
    let _ = writeln!(
        summary,
        "expected controls: {}/{} found{}",
        found,
        expected.len(),
        if missing.is_empty() {
            String::new()
        } else {
            format!(", missing {}", missing.join(", "))
        }
    );
    for label in &missing {
        let _ = writeln!(
            summary,
            "  missing {label}: {}",
            missing_reason(label, &document, &whole, &reach_ctx)
        );
    }
    let _ = writeln!(
        summary,
        "scripts: {}/{} classic scripts completed; uncaught (deduplicated) {} — {}; first: {}",
        scripts.completed,
        scripts.run,
        js_verdict.uncaught_dedup,
        js_verdict.kinds(),
        js_verdict.first_error.as_deref().unwrap_or("-")
    );
    let _ = writeln!(
        summary,
        "scripts (round 5): classic {}/{} (nomodule {}/{}) · module {}/{} · dynamic {}/{}; first blocker: {}; closed details {} hiding {} observed elements",
        scripts.completed,
        scripts.run,
        scripts.nomodule_completed,
        scripts.nomodule_run,
        scripts.modules_completed,
        scripts.modules,
        scripts.dynamic_completed,
        scripts.dynamic,
        js_verdict5.first_blocker(),
        details.closed,
        details.hidden_elements
    );
    let _ = write!(summary, "{}", reachability.summary);
    let _ = writeln!(
        summary,
        "survey cache: {} offline misses ({}), {} non-GET refused",
        cache.offline_misses.len(),
        miss_kinds(&cache.offline_misses),
        cache.refused_non_get
    );
    for miss in cache.offline_misses.iter().take(20) {
        let _ = writeln!(summary, "  miss: {}", without_query(miss));
    }
    let _ = writeln!(summary, "layout: {}", anomalies.headline());
    let _ = writeln!(summary, "document height: {}", whole.document_height);
    write(&out, "summary.txt", &summary);
    print!("{summary}");

    let css_bytes = state.stylesheet.len() + inline_css.len();
    let final_url = state
        .current_url
        .as_ref()
        .map(|u| without_query(&u.to_string()).to_string())
        .unwrap_or_else(|| "-".into());
    // Step 4 P (N5): last — it rewrites the sheets and marks the DOM.
    let page_url = state.current_url.as_ref().map(|u| u.to_string());
    let external_css = state.stylesheet.clone();
    drop(document);
    let defined = defined_probe::run(
        &mut browser,
        &whole,
        &external_css,
        &inline_css,
        page_url.as_deref(),
        media_ctx,
    );
    write(&out, "defined.txt", &defined.text);
    // Round 6 P5 (iii): clicks on fresh loads — after everything else.
    let shadow = match &shadow_seen {
        Some((found, reached)) => {
            let shadow = shadow_probe::run(
                &mut browser,
                &url,
                &shadow_list,
                found,
                reached,
                shadow_probe::Reacts::Revision,
            );
            write(&out, "shadow.txt", &shadow.text);
            shadow
        }
        None => shadow_probe::ShadowControls::default(),
    };
    let shadow7 = match &shadow_seen7 {
        Some((found, reached)) => {
            let shadow = shadow_probe::run(
                &mut browser,
                &url,
                &shadow_list7,
                found,
                reached,
                shadow_probe::Reacts::RevisionOrFocus,
            );
            write(&out, "shadow7.txt", &shadow.text);
            shadow
        }
        None => shadow_probe::ShadowControls::default(),
    };
    let round7 = Round7 {
        overlap: text_overlap,
        shadow: shadow7,
    };

    round6.shadow = shadow;
    let columns = Columns {
        defined: &defined,
        url: &url,
        result,
        load_ms,
        whole: &whole,
        viewport: &viewport,
        css: &css_report.counts,
        slivers: anomalies.slivers.len(),
        widest: anomalies.widest,
        clip: anomalies.clip_counts(),
        script_errors,
        console_errors,
        cache: &cache,
        expected: expected.len(),
        found,
        missing: &missing,
        css_bytes,
        final_url,
        reach: &reachability,
        slivers_lines: anomalies.slivers_lines,
        js: &js_verdict,
        scripts,
        imports_cached: imports_cached(&css_report.counts.import_targets),
        anomalies: &anomalies,
        display_contents,
        style_layout_ms,
        js5: &js_verdict5,
        details,
        round6: &round6,
        round7: &round7,
        round10: &round10,
    };
    let mut row = Row::default();
    push_columns(&mut row, Some(&columns));
    write(&out, "summary.tsv", &row.render());
}

struct Columns<'a> {
    round6: &'a Round6,
    round7: &'a Round7,
    round10: &'a Round10,
    js5: &'a classify::JsVerdict,
    details: ClosedDetails,
    defined: &'a defined_probe::DefinedProbe,
    anomalies: &'a Anomalies,
    display_contents: usize,
    style_layout_ms: f64,
    url: &'a str,
    result: &'a str,
    load_ms: u128,
    whole: &'a Observation,
    viewport: &'a Observation,
    css: &'a CssCounts,
    slivers: usize,
    widest: f32,
    clip: ClipCounts,
    script_errors: usize,
    console_errors: usize,
    cache: &'a net::SurveyCacheStats,
    expected: usize,
    found: usize,
    missing: &'a [String],
    css_bytes: usize,
    final_url: String,
    reach: &'a Reachability,
    slivers_lines: usize,
    js: &'a classify::JsVerdict,
    scripts: js::ScriptSurveyStats,
    imports_cached: usize,
}

/// The `summary.tsv` columns, in order. `None` = header only (values "-"),
/// so `--header` and a real row can never disagree.
fn push_columns(row: &mut Row, columns: Option<&Columns>) {
    let mut col = |name: &'static str, value: &dyn Fn(&Columns) -> String| {
        row.push(name, &columns.map(value).unwrap_or_default());
    };
    col("url", &|c| c.url.to_string());
    col("result", &|c| c.result.to_string());
    col("load_ms", &|c| c.load_ms.to_string());
    col("elements", &|c| c.whole.total_elements.to_string());
    col("viewport_elements", &|c| {
        c.viewport.elements.len().to_string()
    });
    col("text_blocks", &|c| c.whole.text.len().to_string());
    col("decl_drop_ours", &|c| c.css.decl_ours.to_string());
    col("decl_drop_browser", &|c| c.css.decl_browser.to_string());
    col("rule_drop_ours", &|c| c.css.rule_ours.to_string());
    col("rule_drop_browser", &|c| c.css.rule_browser.to_string());
    col("slivers", &|c| c.slivers.to_string());
    col("script_errors", &|c| c.script_errors.to_string());
    col("console_errors", &|c| c.console_errors.to_string());
    col("offline_miss", &|c| {
        c.cache.offline_misses.len().to_string()
    });
    col("miss_kinds", &|c| miss_kinds(&c.cache.offline_misses));
    col("non_get_refused", &|c| c.cache.refused_non_get.to_string());
    col("controls_found", &|c| format!("{}/{}", c.found, c.expected));
    col("controls_missing", &|c| c.missing.join(";"));
    col("decl_kept", &|c| c.css.decl_kept.to_string());
    col("rule_kept", &|c| c.css.rule_kept.to_string());
    col("keyword_fallback", &|c| c.css.keyword_fallback.to_string());
    col("parse_only", &|c| c.css.parse_only.to_string());
    col("iacvt", &|c| c.css.iacvt.to_string());
    col("var_keyword_fallback", &|c| {
        c.css.var_keyword_fallback.to_string()
    });
    col("decl_drop_total", &|c| c.css.drop_total().to_string());
    // Step 3 (overflow clipping): see `ClipCounts`.
    col("clip_boxes", &|c| c.clip.clip_boxes.to_string());
    col("slivers_in_clip", &|c| c.clip.slivers_in_clip.to_string());
    col("slivers_in_sr", &|c| c.clip.slivers_in_sr.to_string());
    col("slivers_painted", &|c| c.clip.slivers_painted.to_string());
    col("slivers_sr_painted", &|c| {
        c.clip.slivers_sr_painted.to_string()
    });
    col("text_hidden", &|c| c.clip.text_hidden.to_string());
    col("text_hidden_sr", &|c| c.clip.text_hidden_sr.to_string());
    col("text_hidden_offpage", &|c| {
        c.clip.text_hidden_offpage.to_string()
    });
    col("text_hidden_other", &|c| {
        c.clip.text_hidden_other.to_string()
    });
    col("text_cut", &|c| c.clip.text_cut.to_string());
    col("clip_groups", &|c| c.clip.clip_groups.to_string());
    col("elements_clipped_out", &|c| {
        c.clip.elements_clipped_out.to_string()
    });
    col("raster_ms", &|c| format!("{:.1}", c.clip.raster_ms));
    col("raster_unclipped_ms", &|c| {
        format!("{:.1}", c.clip.raster_unclipped_ms)
    });
    // Step 4 (selectors): rules dropped over a pseudo, ours only.
    col("rule_drop_step4", &|c| c.css.rule_step4.to_string());
    col("rule_drop_pseudo_element", &|c| {
        c.css.rule_pseudo_element.to_string()
    });
    col("rule_drop_no_pseudo", &|c| c.css.rule_no_pseudo.to_string());
    col("rule_blockers", &|c| c.css.rule_blockers.clone());
    col("style_ms", &|c| format!("{:.1}", c.css.style_ms));
    // Step 5 (calc / viewport units / grid track functions): drops in
    // `decl_drop_total` whose value has a step-5 feature
    // (`css::value_features`), by kind, and `feature:drops` over all kinds.
    col("drop_step5", &|c| {
        c.css.step5.iter().sum::<usize>().to_string()
    });
    col("drop_step5_ours", &|c| c.css.step5[0].to_string());
    col("drop_step5_iacvt", &|c| c.css.step5[1].to_string());
    col("drop_step5_keyword", &|c| {
        (c.css.step5[2] + c.css.step5[3]).to_string()
    });
    col("drop_step5_causes", &|c| c.css.step5_causes.clone());
    col("widest_box", &|c| format!("{:.0}", c.widest));
    // Step 5r: the computed-time drops Chrome makes too (`decl_drop_total`
    // keeps its frozen meaning, for comparisons across labels).
    col("keyword_fallback_browser", &|c| {
        c.css.keyword_fallback_browser.to_string()
    });
    col("iacvt_browser", &|c| c.css.iacvt_browser.to_string());
    col("decl_drop_total_ours", &|c| {
        c.css.drop_total_ours().to_string()
    });
    col("at_skipped_ours", &|c| c.css.at_ours.to_string());
    col("at_skipped_browser", &|c| c.css.at_browser.to_string());
    col("at_skipped_bytes", &|c| c.css.at_skipped_bytes.to_string());
    col("at_skipped_pct", &|c| {
        format!(
            "{:.1}",
            c.css.at_skipped_bytes as f64 * 100.0 / c.css_bytes.max(1) as f64
        )
    });
    col("at_skipped_by_name", &|c| c.css.at_skipped_by_name.clone());
    col("import", &|c| c.css.imports.to_string());
    col("nesting", &|c| c.css.nesting.to_string());
    col("media", &|c| c.css.media.to_string());
    col("media_rules", &|c| c.css.media_rules.to_string());
    col("media_applied", &|c| c.css.media_applied.to_string());
    col("media_wrong", &|c| c.css.media_wrong.to_string());
    col("media_wrong_applied", &|c| {
        c.css.media_wrong_applied.to_string()
    });
    col("media_invalid", &|c| c.css.media_invalid.to_string());
    col("media_attr_sheets", &|c| {
        c.css.media_attr_sheets.to_string()
    });
    col("layer_blocks", &|c| c.css.layer_blocks.to_string());
    col("layer_statements", &|c| c.css.layer_statements.to_string());
    col("layer_rules", &|c| c.css.layer_rules.to_string());
    col("supports", &|c| c.css.supports.to_string());
    col("supports_true", &|c| c.css.supports_true.to_string());
    col("supports_false", &|c| c.css.supports_false.to_string());
    col("supports_rules", &|c| c.css.supports_rules.to_string());
    col("supports_applied", &|c| c.css.supports_applied.to_string());
    col("decl_reasons", &|c| c.css.decl_reasons.clone());
    col("css_bytes", &|c| c.css_bytes.to_string());
    col("document_height", &|c| {
        format!("{:.0}", c.whole.document_height)
    });
    col("final_url", &|c| c.final_url.clone());
    // --- compat round 4 step 0 (docs/compat-round4.md 0단계) ---
    // P1: observed elements `visibility`-hidden / `pointer-events: none` by
    // their nearest declaration (the old engine inherits neither).
    col("obs_hidden_visibility", &|c| {
        c.reach.hidden_visibility.to_string()
    });
    col("obs_pointer_none", &|c| c.reach.pointer_none.to_string());
    // P2: the frozen union (one category per element), P2b ours split.
    col("obs_unreachable", &|c| c.reach.total.to_string());
    col("obs_unreachable_ours", &|c| c.reach.ours.to_string());
    col("obs_unreachable_rate", &|c| {
        format!(
            "{:.4}",
            c.reach.ours as f64 / c.whole.total_elements.max(1) as f64
        )
    });
    col("obs_u_hidden", &|c| c.reach.hidden.to_string());
    col("obs_u_clipped", &|c| c.reach.clipped.to_string());
    col("obs_u_offscreen_x", &|c| c.reach.offscreen_x.to_string());
    col("obs_u_offscreen_x_ours", &|c| {
        c.reach.offscreen_x_ours.to_string()
    });
    col("obs_u_intercepted", &|c| c.reach.intercepted.to_string());
    col("obs_u_intercepted_ours", &|c| {
        c.reach.intercepted_ours.to_string()
    });
    // The first frozen P2b table (before the vertical row), kept beside.
    col("obs_unreachable_ours_p2b0", &|c| {
        c.reach.ours_p2b0.to_string()
    });
    col("obs_u_intercepted_ours_p2b0", &|c| {
        c.reach.intercepted_ours_p2b0.to_string()
    });
    col("obs_u_i_above_page", &|c| c.reach.above_page.to_string());
    col("obs_u_i_pointer_none", &|c| {
        c.reach.pointer_none_overlay.to_string()
    });
    col("obs_u_i_z_order", &|c| c.reach.z_order.to_string());
    col("obs_u_i_other", &|c| c.reach.other.to_string());
    col("obs_u_i_other_no_hit", &|c| {
        c.reach.other_no_hit.to_string()
    });
    col("obs_u_i_other_ancestor", &|c| {
        c.reach.other_ancestor.to_string()
    });
    // P3: slivers judged per line.
    col("slivers_lines", &|c| c.slivers_lines.to_string());
    // P4: script errors (`classify.rs`) and how far the classic scripts got.
    col("js_scripts", &|c| {
        format!("{}/{}", c.scripts.completed, c.scripts.run)
    });
    // P6: `@import` targets and how many the cache holds.
    col("import_sheets", &|c| c.css.import_targets.len().to_string());
    col("import_cached", &|c| c.imports_cached.to_string());
    push_js_columns(row, columns.map(|c| c.js));
    // --- compat round 4 step 3 P (docs/compat-round4.md 3단계) ---
    let mut col = |name: &'static str, value: &dyn Fn(&Columns) -> String| {
        row.push(name, &columns.map(value).unwrap_or_default());
    };
    col("wide_boxes", &|c| c.anomalies.wide_boxes.to_string());
    col("wide_origins", &|c| c.anomalies.wide_origins.to_string());
    col("widest_origin", &|c| c.anomalies.widest_origin.clone());
    col("widest_ws", &|c| c.anomalies.widest_ws.clone());
    col("cells_zero_width", &|c| {
        c.anomalies.cells_zero_width.to_string()
    });
    col("display_contents", &|c| c.display_contents.to_string());
    col("style_layout_ms", &|c| format!("{:.1}", c.style_layout_ms));
    // --- compat round 4 step 4 P (4단계 — N5, `defined.txt`) ---
    col("def_rules", &|c| c.defined.rules.to_string());
    col("def_hide_rules", &|c| c.defined.hide_rules.to_string());
    col("def_hide_live", &|c| c.defined.hide_live.to_string());
    col("undef_ce", &|c| c.defined.undef_ce.to_string());
    col("undef_ce_tags", &|c| c.defined.undef_tags.to_string());
    col("def_matched", &|c| c.defined.matched.to_string());
    col("def_matched_ce", &|c| c.defined.matched_ce.to_string());
    col("def_matched_rendered", &|c| {
        c.defined.matched_rendered.to_string()
    });
    col("def_na_plus", &|c| c.defined.na_plus.to_string());
    col("def_na_minus", &|c| c.defined.na_minus.to_string());
    col("def_ga_lost", &|c| c.defined.ga_lost.to_string());
    col("def_ga_lost_d3", &|c| c.defined.ga_lost_d3.to_string());
    col("def_ga_gained", &|c| c.defined.ga_gained.to_string());
    col("module_scripts", &|c| c.defined.modules.clone());
    // Round 4 step 5a: the combined total under the table before the
    // `spec-invalid` row (docs/compat-round4.md "5a — 분류표 먼저").
    col("decl_drop_total_ours_5a0", &|c| {
        (c.css.drop_total_ours() + c.css.spec_invalid).to_string()
    });
    // --- compat round 5 step 0 (docs/compat-round5.md 0단계) ---
    // P1: ③ four ways, `done/total` each. Classic = the parser's classic
    // scripts (the same value as `js_scripts`), nomodule ⊂ classic, module
    // = the document's module scripts, dynamic = JS-type scripts a page
    // script connected (`js/insertion.rs`).
    col("js_classic", &|c| {
        format!("{}/{}", c.scripts.completed, c.scripts.run)
    });
    col("js_nomodule", &|c| {
        format!(
            "{}/{}",
            c.scripts.nomodule_completed, c.scripts.nomodule_run
        )
    });
    col("js_module", &|c| {
        format!("{}/{}", c.scripts.modules_completed, c.scripts.modules)
    });
    col("js_dynamic", &|c| {
        format!("{}/{}", c.scripts.dynamic_completed, c.scripts.dynamic)
    });
    // P2: the frozen `obs_u_clipped` split — `clipped` (new definition)
    // and `scrollable` (scrolling its scroll containers shows it).
    col("obs_u_clipped5", &|c| c.reach.clipped5.to_string());
    col("obs_u_scrollable", &|c| c.reach.scrollable.to_string());
    push_js_columns5(row, columns.map(|c| c.js5));
    // P5: closed `<details>` and the observed elements step 1a hides.
    let mut col = |name: &'static str, value: &dyn Fn(&Columns) -> String| {
        row.push(name, &columns.map(value).unwrap_or_default());
    };
    col("details_closed", &|c| c.details.closed.to_string());
    col("details_hidden_elements", &|c| {
        c.details.hidden_elements.to_string()
    });
    // Round 5 1c: ②s's numerator (the denominator is `obs_u_scrollable`).
    col("scrollable_reached", &|c| {
        c.reach.scrollable_reached.to_string()
    });
    // Round 5 stage 2, inserted measurement 1/2 (D9 ②′ rule 5b): the ours
    // components without the checkboxes / radios the click reaches through
    // a label (`ReachContext::reached_through_label`), their sum (②′'s new
    // numerator) and what the rule took out. The columns before stay.
    col("obs_u_hidden5b", &|c| c.reach.hidden5b.to_string());
    col("obs_u_clipped5b", &|c| c.reach.clipped5b.to_string());
    col("obs_u_offscreen_x5b", &|c| {
        c.reach.offscreen_x5b.to_string()
    });
    col("obs_u_intercepted5b", &|c| {
        c.reach.intercepted5b.to_string()
    });
    col("obs_unreachable5b", &|c| {
        (c.reach.hidden5b + c.reach.clipped5b + c.reach.offscreen_x5b + c.reach.intercepted5b)
            .to_string()
    });
    col("obs_u_label_reached", &|c| {
        c.reach.label_reached.to_string()
    });
    // Round 6 step 0 (docs/compat-round6.md D8) — new columns after every
    // frozen one; the columns before stay.
    push_columns6(row, columns);
    // Round 7 step 0 (docs/compat-round7.md) — after round 6's.
    push_columns7(row, columns);
    // 10th survey (docs/compat-survey10.md) — after round 7's.
    push_columns10(row, columns);
}

/// What the 10th survey adds to a run's row.
struct Round10 {
    /// `None` without `MB_NET_CACHE` (nothing to read the scripts from).
    refs: Option<platform_refs::ApiRefs>,
    tags: platform_refs::Tags,
}

/// 10th survey columns: the APIs the served scripts name that the engine
/// lacks or stubs (`api_refs10`, empty without a cache), how much was
/// scanned, and the final document's media / frame elements.
fn push_columns10(row: &mut Row, columns: Option<&Columns>) {
    let mut col = |name: &'static str, value: &dyn Fn(&Columns) -> String| {
        row.push(name, &columns.map(value).unwrap_or_default());
    };
    col("api_refs10", &|c| {
        c.round10
            .refs
            .as_ref()
            .map(|r| r.missing_names().join(","))
            .unwrap_or_default()
    });
    col("scripts_scanned10", &|c| {
        c.round10
            .refs
            .as_ref()
            .map(|r| format!("{}/{}", r.bodies, r.bytes))
            .unwrap_or_default()
    });
    for (name, tag) in [
        ("tag_video10", "video"),
        ("tag_audio10", "audio"),
        ("tag_canvas10", "canvas"),
        ("tag_iframe10", "iframe"),
        ("tag_embed10", "embed"),
    ] {
        col(name, &|c| c.round10.tags.count(tag).to_string());
    }
    col("iframe_hosts10", &|c| c.round10.tags.frame_hosts_column());
    col("shadow_hosts10", &|c| {
        c.round10.tags.shadow_hosts.to_string()
    });
}

/// Round 7 step 0 columns: 0c the overlapping painted text pairs (and the
/// texts counted, and the pairs by kind `size0/dup/stack/other`); 0f ⑥ on the
/// round-7 mdn list (`-` elsewhere, like round 6's).
fn push_columns7(row: &mut Row, columns: Option<&Columns>) {
    let mut col = |name: &'static str, value: &dyn Fn(&Columns) -> String| {
        row.push(name, &columns.map(value).unwrap_or_default());
    };
    col("texts7", &|c| c.round7.overlap.texts.to_string());
    col("text_overlap7", &|c| c.round7.overlap.pairs.to_string());
    col("text_overlap7_kinds", &|c| {
        let o = &c.round7.overlap;
        format!("{}/{}/{}/{}", o.size0, o.dup, o.stack, o.other)
    });
    let shadow = |c: &Columns, n: usize| {
        if c.round7.shadow.applies {
            format!("{n}/{}", c.round7.shadow.total)
        } else {
            String::new()
        }
    };
    col("shadow7_found", &|c| shadow(c, c.round7.shadow.found));
    col("shadow7_reached", &|c| shadow(c, c.round7.shadow.reached));
    col("shadow7_reacts", &|c| shadow(c, c.round7.shadow.reacts));
}

/// What round 7's step 0 adds to a run's row.
struct Round7 {
    overlap: overlap::TextOverlap,
    shadow: shadow_probe::ShadowControls,
}

/// Round 6 step 0 columns: P3 `obs_u_intercepted6`; P2/P4 the first
/// uncaught exception under the round-6 list and its script, every
/// missing-api name under that list.
fn push_columns6(row: &mut Row, columns: Option<&Columns>) {
    let mut col = |name: &'static str, value: &dyn Fn(&Columns) -> String| {
        row.push(name, &columns.map(value).unwrap_or_default());
    };
    col("obs_u_intercepted6", &|c| c.reach.intercepted6.to_string());
    col("js_first_err6", &|c| c.round6.js.first_blocker());
    col("js_first_err6_src", &|c| c.round6.first_err_src.clone());
    col("js_api_any6", &|c| c.round6.js.any_missing_api.join(","));
    // P5 ⑥: `-` on sites the mdn list doesn't apply to.
    let shadow = |c: &Columns, n: usize| {
        if c.round6.shadow.applies {
            format!("{n}/{}", c.round6.shadow.total)
        } else {
            String::new()
        }
    };
    col("shadow_ctl_found", &|c| shadow(c, c.round6.shadow.found));
    col("shadow_ctl_reached", &|c| {
        shadow(c, c.round6.shadow.reached)
    });
    col("shadow_ctl_reacts", &|c| shadow(c, c.round6.shadow.reacts));
    col("dom_nodes6", &|c| c.round6.dom_nodes.to_string());
}

/// What round 6's step 0 adds to a run's row.
struct Round6 {
    js: classify::JsVerdict,
    /// The script the first `Uncaught` console line is attributed to
    /// (P2): its URL without the query, `(none)` outside every script,
    /// empty without an uncaught line, `?` when the side list lacks it.
    first_err_src: String,
    /// P5 ⑥.
    shadow: shadow_probe::ShadowControls,
    /// D11's node cap check: the document's live arena nodes after load.
    dom_nodes: usize,
}

/// P2: the first `Uncaught` line of `console.txt` (the line the
/// classifier's "first" is), looked up in the runtime's side list.
fn first_error_script(console: &str, uncaught: &[js::UncaughtNote]) -> String {
    let Some(first) = console
        .lines()
        .filter_map(|line| line.split_once('\t').map(|(_, text)| text))
        .find(|text| text.starts_with("Uncaught"))
    else {
        return String::new();
    };
    match uncaught.iter().find(|note| one_line(&note.text) == first) {
        Some(note) if note.script.is_empty() => "(none)".into(),
        Some(note) => without_query(&note.script).to_string(),
        None => "?".into(),
    }
}

/// `uncaught.tsv`: `script<TAB>console line` per uncaught exception (P2).
fn uncaught_lines(uncaught: &[js::UncaughtNote]) -> String {
    uncaught
        .iter()
        .map(|note| {
            let script = if note.script.is_empty() {
                "(none)"
            } else {
                without_query(&note.script)
            };
            format!("{}\t{}\n", one_line(script), one_line(&note.text))
        })
        .collect()
}

/// Round 5 P3 + P4 columns (the new list), shared by a run's row and
/// `--classify`.
fn push_js_columns5(row: &mut Row, verdict: Option<&classify::JsVerdict>) {
    let mut col = |name: &'static str, value: &dyn Fn(&classify::JsVerdict) -> String| {
        row.push(name, &verdict.map(value).unwrap_or_default());
    };
    col("js_first_blocker", &|v| v.first_blocker());
    col("js_api_first5", &|v| {
        v.first_missing_api.clone().unwrap_or_default()
    });
    col("js_api_any5", &|v| v.any_missing_api.join(","));
    col("js_api_kinds5", &|v| v.kinds());
}

/// Round 5 P5.
#[derive(Debug, Clone, Copy, Default)]
struct ClosedDetails {
    /// `<details>` elements without `open` in the document.
    closed: usize,
    /// Observed elements (whole page) a closed `<details>` will hide once
    /// step 1a lands: inside one, outside its first `<summary>` child (none
    /// — nothing hides, D3).
    hidden_elements: usize,
}

fn closed_details(document: &Document, whole: &Observation) -> ClosedDetails {
    let is_tag = |id: NodeId, tag: &str| {
        document
            .element_data(id)
            .is_some_and(|e| e.tag_name.eq_ignore_ascii_case(tag))
    };
    let closed = |id: NodeId| {
        is_tag(id, "details")
            && document
                .element_data(id)
                .is_some_and(|e| !e.attributes.contains_key("open"))
    };
    let first_summary = |details: NodeId| {
        document
            .get(details)?
            .children
            .iter()
            .copied()
            .find(|&c| is_tag(c, "summary"))
    };
    let mut out = ClosedDetails::default();
    let mut stack: Vec<NodeId> = document.roots().to_vec();
    while let Some(id) = stack.pop() {
        out.closed += usize::from(closed(id));
        if let Some(node) = document.get(id) {
            stack.extend(node.children.iter().copied());
        }
    }
    for element in &whole.elements {
        // Walk up keeping the child we came from: hidden by the first
        // closed ancestor whose first summary isn't on the path.
        let mut child = element.id;
        let mut at = document.get(element.id).and_then(|n| n.parent);
        let mut guard = 0;
        while let Some(parent) = at {
            guard += 1;
            if guard > 4 * mb_page::dom::MAX_DOM_DEPTH {
                break;
            }
            if closed(parent)
                && let Some(summary) = first_summary(parent)
                && summary != child
            {
                out.hidden_elements += 1;
                break;
            }
            child = parent;
            at = document.get(parent).and_then(|n| n.parent);
        }
    }
    out
}

/// `fonts.txt` (docs/font-family.md): the names the page's text asks for
/// against its `@font-face` rules and the installed fonts.
fn font_report(
    state: &mb_page::state::BrowserState,
    inline_css: &str,
    lists: &BTreeMap<Vec<String>, fonts::Chars>,
) -> String {
    // What the engine asked for, from the cache: `current_url` may have
    // moved since (`history.replaceState`).
    let asked: Option<Vec<String>> = std::env::var_os("MB_NET_CACHE").map(|_| {
        let stats = net::survey_stats();
        let served = stats.served.iter().map(|r| (r.kind, &r.url));
        let missed = stats.misses.iter().map(|r| (r.kind, &r.url));
        served
            .chain(missed)
            .filter(|(kind, _)| *kind == net::RequestKind::Font)
            .map(|(_, url)| url.to_string())
            .collect()
    });
    let mut faces: Vec<_> = state
        .active_link_sheets()
        .iter()
        .flat_map(|(url, css)| {
            let sheet = if state.link_sheets.contains_key(url) {
                fonts::Sheet::Linked
            } else {
                fonts::Sheet::Script
            };
            let mut faces = fonts::faces(css, sheet);
            for face in &mut faces {
                if let Some(asked) = &asked {
                    face.note_address(url, asked);
                }
            }
            faces
        })
        .collect();
    faces.extend(fonts::faces(inline_css, fonts::Sheet::Inline));
    let known = fonts::Known {
        faces,
        page: state
            .font_data
            .iter()
            .flat_map(|font| mb_page::state::font_file_families(&font.data))
            .collect(),
        system: mb_page::state::system_families(),
        system_faces: mb_page::state::system_face_names(),
    };
    fonts::render(&known, lists)
}

/// Step 3 P: styled elements with `display: contents`, not counting
/// `display: none` subtrees (iterative — page trees can be deep).
fn count_display_contents(root: &style::StyledNode) -> usize {
    let mut count = 0;
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        match node.value("display") {
            Some(Value::Keyword(k)) if k == "none" => continue,
            Some(Value::Keyword(k)) if k == "contents" => count += 1,
            _ => {}
        }
        stack.extend(node.children.iter());
    }
    count
}

/// The P4 columns, shared by a run's row and `--classify`.
fn push_js_columns(row: &mut Row, verdict: Option<&classify::JsVerdict>) {
    let mut col = |name: &'static str, value: &dyn Fn(&classify::JsVerdict) -> String| {
        row.push(name, &verdict.map(value).unwrap_or_default());
    };
    col("js_first_error", &|v| {
        v.first_error.clone().unwrap_or_default()
    });
    col("js_missing_api", &|v| {
        v.first_missing_api.clone().unwrap_or_default()
    });
    col("js_any_missing_api", &|v| v.any_missing_api.join(","));
    col("js_error_kinds", &|v| v.kinds());
    col("uncaught_dedup", &|v| v.uncaught_dedup.to_string());
}

/// The frozen P4 list (compiled in: a list change rebuilds the probe) —
/// round 4's rows only, for the frozen columns.
fn api_list() -> classify::ApiList {
    classify::ApiList::parse_round4(include_str!("../../../scripts/compat-js-apis.tsv"))
}

/// Round 5's list (up to the `r5` rows) — the `js_api_*5` /
/// `js_first_blocker` columns.
fn api_list5() -> classify::ApiList {
    classify::ApiList::parse(include_str!("../../../scripts/compat-js-apis.tsv"))
}

/// Round 6's list (every row) — the `*6` js columns.
fn api_list6() -> classify::ApiList {
    classify::ApiList::parse_round6(include_str!("../../../scripts/compat-js-apis.tsv"))
}

fn dom_text_of(document: &Document, id: NodeId) -> String {
    let mut text = String::new();
    let mut stack = vec![id];
    while let Some(n) = stack.pop() {
        match document.get(n).map(|d| &d.node_type) {
            Some(NodeType::Text(t)) => text.push_str(t),
            Some(NodeType::Element(e)) if matches!(e.tag_name.as_str(), "script" | "style") => {}
            Some(NodeType::Element(_)) => {
                if let Some(d) = document.get(n) {
                    stack.extend(d.children.iter().rev());
                }
            }
            Some(NodeType::Comment(_) | NodeType::DocumentFragment) | None => {}
        }
        if text.len() > 2000 {
            break;
        }
    }
    text
}

/// One `summary.tsv` row with its header, column order = push order.
#[derive(Default)]
struct Row {
    names: Vec<&'static str>,
    values: Vec<String>,
}

impl Row {
    fn push(&mut self, name: &'static str, value: &str) {
        self.names.push(name);
        let value = one_line(value);
        self.values
            .push(if value.is_empty() { "-".into() } else { value });
    }

    fn render(&self) -> String {
        format!("{}\n{}\n", self.names.join("\t"), self.values.join("\t"))
    }
}

fn one_line(text: &str) -> String {
    text.replace(['\t', '\n', '\r'], " ")
}

fn without_query(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or(url)
}

/// What a load-error page says about the response: 401/403/429/503 or a
/// challenge are a bot block (recorded, never worked around).
fn is_blocked(error_page_text: &str) -> bool {
    ["401", "403", "429", "503"]
        .iter()
        .any(|code| error_page_text.contains(&format!("http status {code}")))
}

/// Offline misses by kind, from the URL path's extension.
fn miss_kinds(misses: &[String]) -> String {
    let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
    for miss in misses {
        let path = without_query(miss.rsplit(' ').next().unwrap_or(miss));
        let ext = path
            .rsplit('/')
            .next()
            .and_then(|file| file.rsplit_once('.'))
            .map(|(_, ext)| ext.to_ascii_lowercase())
            .unwrap_or_default();
        let kind = match ext.as_str() {
            "css" => "css",
            "js" | "mjs" => "js",
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "ico" | "avif" => "img",
            "woff" | "woff2" | "ttf" | "otf" => "font",
            _ => "other",
        };
        *kinds.entry(kind).or_default() += 1;
    }
    kinds
        .iter()
        .map(|(kind, count)| format!("{kind}:{count}"))
        .collect::<Vec<_>>()
        .join(",")
}

/// `role:substring;role:a|b` → pairs (blank items skipped).
fn parse_expected(spec: &str) -> Vec<(String, String)> {
    spec.split(';')
        .filter_map(|item| item.trim().split_once(':'))
        .map(|(role, name)| (role.trim().to_ascii_lowercase(), name.trim().to_lowercase()))
        .filter(|(role, name)| !role.is_empty() && !name.is_empty())
        .collect()
}

/// (found count, missing `role:name` labels).
fn match_expected(expected: &[(String, String)], whole: &Observation) -> (usize, Vec<String>) {
    let mut missing = Vec::new();
    for (role, name) in expected {
        let hit = whole.elements.iter().any(|e| {
            let element_name = e.name.to_lowercase();
            e.role.as_str() == role
                && name
                    .split('|')
                    .any(|alternative| element_name.contains(alternative.trim()))
        });
        if !hit {
            missing.push(format!("{role}:{name}"));
        }
    }
    (expected.len() - missing.len(), missing)
}

/// `role<TAB>name` per element in document order, without ids (ids shift
/// whenever an earlier element appears), so two runs diff cleanly.
fn element_lines(whole: &Observation) -> String {
    let mut text = String::new();
    for element in &whole.elements {
        let _ = writeln!(
            text,
            "{}\t{}",
            element.role.as_str(),
            clip(&one_line(&element.name), 120)
        );
    }
    text
}

fn write(dir: &Path, name: &str, text: &str) {
    fs::write(dir.join(name), text).expect("write report");
}

fn clip(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text.to_string(),
    }
}

/// (`<img>` count, with `src`, only `data-src`/`srcset`, `data:` src).
fn image_stats(document: &Document) -> (usize, usize, usize, usize) {
    let mut stats = (0, 0, 0, 0);
    let mut stack: Vec<NodeId> = document.roots().to_vec();
    while let Some(id) = stack.pop() {
        let Some(node) = document.get(id) else {
            continue;
        };
        if let NodeType::Element(element) = &node.node_type
            && element.tag_name == "img"
        {
            stats.0 += 1;
            let src = element
                .attributes
                .get("src")
                .map(|s| s.trim())
                .unwrap_or("");
            if !src.is_empty() {
                stats.1 += 1;
                if src.starts_with("data:") {
                    stats.3 += 1;
                }
            } else if element.attributes.contains_key("data-src")
                || element.attributes.contains_key("srcset")
            {
                stats.2 += 1;
            }
        }
        stack.extend(node.children.iter().copied());
    }
    stats
}

/// Every text node, in document order, joined by spaces.
fn dom_text(document: &Document) -> String {
    let mut parts = Vec::new();
    let mut stack: Vec<NodeId> = document.roots().iter().rev().copied().collect();
    while let Some(id) = stack.pop() {
        let Some(node) = document.get(id) else {
            continue;
        };
        if let NodeType::Text(text) = &node.node_type
            && !text.trim().is_empty()
        {
            parts.push(text.trim().to_string());
        }
        stack.extend(node.children.iter().rev().copied());
    }
    parts.join(" ")
}

/// Every `<style>`'s sheet: its text, or the rule list `insertRule` /
/// `deleteRule` left (compat round 7 2f — styled-components moves its
/// server-rendered rules into a script-made `<style>` that way).
fn inline_style_text(document: &Document, js: &mb_page::js::JsRuntime) -> String {
    let mut css = String::new();
    let mut stack: Vec<NodeId> = document.roots().iter().rev().copied().collect();
    while let Some(id) = stack.pop() {
        let Some(node) = document.get(id) else {
            continue;
        };
        if let NodeType::Element(element) = &node.node_type
            && element.tag_name.eq_ignore_ascii_case("style")
        {
            // `<style media=…>` as a block, the way the engine joins it
            // (docs/compat-round3.md 2.1) — so the counts match what applies.
            let media = sheet_media(element.attributes.get("media"));
            if let Some(media) = media {
                let _ = writeln!(css, "@media {media} {{");
            }
            if let Some(rules) = js.style_sheet_cssom_text(id) {
                css.push_str(&rules);
                css.push('\n');
            } else {
                for child in &node.children {
                    if let Some(NodeType::Text(text)) = document.get(*child).map(|n| &n.node_type) {
                        css.push_str(text);
                        css.push('\n');
                    }
                }
            }
            if media.is_some() {
                css.push_str("}\n");
            }
        }
        stack.extend(node.children.iter().rev().copied());
    }
    css
}

/// A `media` attribute that limits a sheet (`None` = applies everywhere).
fn sheet_media(media: Option<&String>) -> Option<&str> {
    media
        .map(|m| m.trim())
        .filter(|m| !m.is_empty() && !m.eq_ignore_ascii_case("all"))
}

/// `<link rel=stylesheet>` and `<style>` elements with a limiting `media`.
fn media_attr_sheets(document: &Document) -> usize {
    let mut count = 0;
    let mut stack: Vec<NodeId> = document.roots().iter().rev().copied().collect();
    while let Some(id) = stack.pop() {
        let Some(node) = document.get(id) else {
            continue;
        };
        if let NodeType::Element(element) = &node.node_type {
            let tag = element.tag_name.to_ascii_lowercase();
            let sheet = tag == "style"
                || (tag == "link"
                    && element
                        .attributes
                        .get("rel")
                        .is_some_and(|rel| rel.eq_ignore_ascii_case("stylesheet")));
            if sheet && sheet_media(element.attributes.get("media")).is_some() {
                count += 1;
            }
        }
        stack.extend(node.children.iter().rev().copied());
    }
    count
}
