// --- compat round 6 3c: counters and list markers (D6 A) -----------------

use super::*;
use crate::style::{StyledNode, counters::format_counter};

fn styled(html: &str, css: &str) -> StyledNode {
    let (document, root) = parse_html(html);
    style::style_tree(&document, root, &[parse_css(css)])
}

/// `::before` texts (and, with `after`, `::after` texts) in document order.
fn generated_texts(node: &StyledNode, after: bool, out: &mut Vec<String>) {
    if let Some(generated) = &node.generated {
        let side = if after {
            &generated.after
        } else {
            &generated.before
        };
        if let Some(text) = side {
            out.push(text.text.clone());
        }
    }
    for child in &node.children {
        generated_texts(child, after, out);
    }
}

fn befores(html: &str, css: &str) -> Vec<String> {
    let mut out = Vec::new();
    generated_texts(&styled(html, css), false, &mut out);
    out
}

fn markers_of(node: &StyledNode, out: &mut Vec<String>) {
    if let Some(marker) = node.generated.as_ref().and_then(|g| g.marker.as_ref()) {
        out.push(marker.clone());
    }
    for child in &node.children {
        markers_of(child, out);
    }
}

fn markers(html: &str, css: &str) -> Vec<String> {
    let mut out = Vec::new();
    markers_of(&styled(html, css), &mut out);
    out
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

#[test]
fn nested_resets_nest_and_counters_joins_them() {
    let css = "ol { counter-reset: s; list-style: none; } li { counter-increment: s; }\
               li::before { content: counters(s, '.') ' '; }";
    let html = "<ol><li>a</li><li>b<ol><li>c</li><li>d</li></ol></li><li>e</li></ol>";
    assert_eq!(
        befores(html, css),
        strings(&["1 ", "2 ", "2.1 ", "2.2 ", "3 "])
    );
}

#[test]
fn a_counter_runs_on_through_following_siblings_and_sibling_resets_replace() {
    // `h2` siblings count on through the body's counter; a `section`
    // reset is in scope for its following siblings too, and the second
    // `section`'s reset replaces the first's instead of nesting in it.
    let css = "body { counter-reset: h; } h2 { counter-increment: h; }\
               h2::before { content: counter(h) '|' counters(h, '.'); }\
               section { counter-reset: h 10; }";
    let html = "<body><h2>a</h2><h2>b</h2><section></section><h2>c</h2>\
                <section></section><h2>d</h2></body>";
    assert_eq!(
        befores(html, css),
        strings(&["1|1", "2|2", "11|2.11", "11|2.11"])
    );
}

#[test]
fn display_none_counts_nothing_and_contents_counts() {
    let css = "ol { counter-reset: n; } li { counter-increment: n; }\
               li::after { content: counter(n); } .gone { display: none; } .c { display: contents; }";
    let html = "<ol><li>a</li><li class=gone>b</li><div class=c><li>c</li></div><li>d</li></ol>";
    let mut out = Vec::new();
    generated_texts(&styled(html, css), true, &mut out);
    assert_eq!(out, strings(&["1", "2", "3"]));
}

#[test]
fn list_markers_follow_start_reversed_and_value() {
    let html = |list: &str| format!("<{list}><li>a</li><li>b</li><li>c</li></{}>", &list[..2]);
    assert_eq!(markers(&html("ol"), ""), strings(&["1. ", "2. ", "3. "]));
    assert_eq!(
        markers(&html("ol start=5"), ""),
        strings(&["5. ", "6. ", "7. "])
    );
    assert_eq!(
        markers(&html("ol reversed"), ""),
        strings(&["3. ", "2. ", "1. "])
    );
    assert_eq!(
        markers(&html("ol reversed start=10"), ""),
        strings(&["10. ", "9. ", "8. "])
    );
    assert_eq!(
        markers("<ol><li>a</li><li value=10>b</li><li>c</li></ol>", ""),
        strings(&["1. ", "10. ", "11. "])
    );
    // An author `counter-reset` replaces the list's own.
    assert_eq!(
        markers(
            "<ol><li>a</li><li>b</li></ol>",
            "ol { counter-reset: other; }"
        ),
        strings(&["1. ", "2. "])
    );
    // `display: none` items take no number; a non-list-item `li` neither.
    assert_eq!(
        markers(
            "<ol><li>a</li><li hidden>b</li><li style='display:block'>c</li><li>d</li></ol>",
            ""
        ),
        strings(&["1. ", "2. "])
    );
}

#[test]
fn list_style_picks_the_marker_and_none_clears_it() {
    let html = "<ul><li>a<ul><li>b<ul><li>c</li></ul></li></ul></li></ul>";
    assert_eq!(
        markers(html, ""),
        strings(&["\u{2022} ", "\u{25E6} ", "\u{25AA} "])
    );
    assert_eq!(
        markers(
            "<ul class=nav><li>a</li><li>b</li></ul>",
            "ul.nav { list-style: none outside; }"
        ),
        Vec::<String>::new()
    );
    assert_eq!(
        markers("<ul><li>a</li></ul>", "li { list-style: none; }"),
        Vec::<String>::new()
    );
    assert_eq!(
        markers("<ul><li>a</li></ul>", "ul { list-style: square inside; }"),
        strings(&["\u{25AA} "])
    );
    assert_eq!(
        markers(
            "<ol><li>a</li><li>b</li></ol>",
            "ol { list-style-type: upper-roman; }"
        ),
        strings(&["I. ", "II. "])
    );
    assert_eq!(
        markers("<ul><li>a</li></ul>", "li { list-style-type: '- '; }"),
        strings(&["- "])
    );
    // An image marker is a picture: no text.
    assert_eq!(
        markers("<ul><li>a</li></ul>", "ul { list-style: url(dot.png); }"),
        Vec::<String>::new()
    );
    // `display: list-item` makes any element a list item.
    assert_eq!(
        markers("<div><p>a</p></div>", "p { display: list-item; }"),
        strings(&["\u{2022} "])
    );
}

#[test]
fn a_pseudo_element_applies_its_own_increment_before_reading() {
    // enwiki's back-links: the span resets, each link's `::before`
    // increments and reads.
    let css = "span { counter-reset: l 0; } span > a::before { counter-increment: l; \
               content: counter(l, lower-alpha); }";
    let html = "<p><span><a href=#1></a><a href=#2></a><a href=#3></a></span>\
                <span><a href=#4></a></span></p>";
    assert_eq!(befores(html, css), strings(&["a", "b", "c", "a"]));
}

#[test]
fn a_counter_style_from_var_is_read_from_the_computed_box() {
    let css = ":root { --s: upper-roman; } ol { counter-reset: r; } li { counter-increment: r; }\
               li a::before { content: '[' counter(r, var(--s)) ']'; }";
    let html = "<ol><li><a href=#1></a></li><li><a href=#2></a></li></ol>";
    assert_eq!(befores(html, css), strings(&["[I]", "[II]"]));
}

#[test]
fn every_pass_starts_with_no_counters() {
    let (document, root) = parse_html("<ol><li>a</li><li>b</li></ol>");
    let sheets = [parse_css("li::before { content: counter(list-item); }")];
    let first = style::style_tree(&document, root, &sheets);
    let second = style::style_tree(&document, root, &sheets);
    assert_eq!(first, second);
    let mut out = Vec::new();
    generated_texts(&second, false, &mut out);
    assert_eq!(out, strings(&["1", "2"]));
}

#[test]
fn counter_styles_format_values() {
    assert_eq!(format_counter(27, "lower-alpha"), "aa");
    assert_eq!(format_counter(52, "upper-latin"), "AZ");
    assert_eq!(format_counter(1994, "lower-roman"), "mcmxciv");
    assert_eq!(format_counter(4000, "upper-roman"), "4000");
    assert_eq!(format_counter(0, "lower-alpha"), "0");
    assert_eq!(format_counter(-3, "lower-greek"), "-3");
    assert_eq!(format_counter(25, "lower-greek"), "αα");
    assert_eq!(format_counter(7, "decimal-leading-zero"), "07");
    assert_eq!(format_counter(-7, "decimal-leading-zero"), "-07");
    assert_eq!(format_counter(12, "decimal-leading-zero"), "12");
    assert_eq!(format_counter(5, "disc"), "\u{2022}");
    assert_eq!(format_counter(5, "none"), "");
    // `@counter-style` names and unknown styles: decimal.
    assert_eq!(format_counter(3, "hangul"), "3");
}
