// The font report of the compat probe (docs/font-family.md), on hand-written
// style sheets and pages.

#[allow(dead_code)] // shared with examples/compat_probe.rs, which uses the rest
#[path = "../examples/compat_support/fonts.rs"]
mod fonts;

use fonts::{Chars, Known, Leads, Sheet, faces, render, text_by_list};
use mb_page::{css, html, style};

const LINKED: &str = r#"
    @font-face { font-family: "Body Face"; src: url(body.ttf) }
    @font-face { font-family: Icons; src: url(icons.eot?#iefix) format("embedded-opentype"),
                 url("icons.ttf") format("truetype") }
    @font-face { font-family: 'Modern'; src: local("Modern"), url(modern.eot) format("embedded-opentype") }
    @font-face { font-family: Versioned; src: url(v.ttf?v=4.7.0) }
    @font-face { font-family: Here; src: local(Here) }
    p { color: red }
"#;

fn list(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| n.to_string()).collect()
}

fn known() -> Known {
    let mut all = faces(LINKED, Sheet::Linked);
    let other = |name: &str| format!("@font-face{{font-family:{name};src:url(i.ttf)}}");
    all.extend(faces(&other("Inline"), Sheet::Inline));
    all.extend(faces(&other("Scripted"), Sheet::Script));
    Known {
        faces: all,
        page: list(&["Body Face"]),
        local: list(&["Modern"]),
        system: list(&["Arial"]),
    }
}

#[test]
fn faces_say_what_the_engine_asks_for() {
    let rows: Vec<_> = known()
        .faces
        .into_iter()
        .map(|f| (f.family, f.asked, f.sources.join(",")))
        .collect();
    let row = |family: &str, file: Option<&str>, sources: &str| {
        (family.to_string(), file.map(String::from), sources.into())
    };
    assert_eq!(
        rows,
        [
            row("Body Face", Some("body.ttf"), "ttf"),
            row("Icons", Some("icons.ttf"), "eot?query,ttf"),
            row("Modern", None, "local,eot"),
            row("Versioned", Some("v.ttf?v=4.7.0"), "ttf?query"),
            row("Here", None, "local"),
            row("Inline", Some("i.ttf"), "ttf"),
            row("Scripted", Some("i.ttf"), "ttf"),
        ]
    );
    let commented = r#"q::before{content:"\""} /* @font-face{font-family:Off;src:url(o.ttf)} */
        [accept="image/*"]{color:red}
        @font-face{src:url('a/*font-family:b.ttf');font-family:On} /* unclosed"#;
    let rows: Vec<_> = faces(commented, Sheet::Linked)
        .into_iter()
        .map(|f| (f.family, f.asked))
        .collect();
    assert_eq!(
        rows,
        [("On".to_string(), Some("a/*font-family:b.ttf".to_string()))]
    );
}

#[test]
fn a_list_leads_to_its_first_name_somebody_has() {
    let known = known();
    for (names, leads, name) in [
        (&["body face", "Arial"][..], Leads::Page, "body face"),
        (&["Icons"], Leads::PageMissing, "Icons"),
        (&["Modern", "Arial"], Leads::PageLocal, "Modern"),
        // Only `local()`: without that font the list goes on.
        (&["Here", "Arial"], Leads::System, "Arial"),
        (&["Nobody", "ARIAL", "serif"], Leads::System, "ARIAL"),
        (&["Nobody", "sans-serif"], Leads::Generic, "sans-serif"),
        (&["Nobody"], Leads::Nothing, ""),
        (&[], Leads::Nothing, ""),
    ] {
        assert_eq!(known.leads(&list(names)), (leads, name), "{names:?}");
    }
}

#[test]
fn a_rule_without_a_file_the_engine_asks_for_is_told_apart() {
    let mut known = known();
    known.local.clear();
    assert_eq!(known.leads(&list(&["Modern"])).0, Leads::PageNotFetched);
}

#[test]
fn text_is_counted_under_the_list_it_inherits() {
    let document = html::parse(
        "<html><body><p>one 둘は三</p><p class=i>abc<b>de</b></p><p class=h>gone</p><p class=g></p>\
         <details><summary>s</summary>shut</details><details open><summary>t</summary>u</details>\
         </body></html>",
    )
    .unwrap();
    let sheet = css::parse(
        "body{font-family:Arial} .i{font-family:Icons,serif} .h{display:none}
         .g::before{content:'xy';font-family:Icons} .g::after{content:'z'}",
    )
    .unwrap();
    let root = *document.roots().last().unwrap();
    let styled = style::style_tree_with_state(
        &document,
        root,
        &[sheet],
        style::InteractionState::default(),
        &css::media::MediaContext::new(800.0, 600.0),
    );
    let lists = text_by_list(&styled);
    let chars = |all, cjk| Some(Chars { all, cjk });
    assert_eq!(lists.get(&list(&["Arial"])).copied(), chars(10, 3));
    assert_eq!(lists.get(&list(&["Icons", "serif"])).copied(), chars(5, 0));
    assert_eq!(lists.get(&list(&["Icons"])).copied(), chars(2, 0));
    assert_eq!(lists.len(), 3);
    let text = render(&known(), &lists);
    assert!(
        text.starts_with(
            "fonts\tchars=17\tpage-local=0\tpage=0\tpage-missing=7\tpage-not-fetched=0\tsystem=10\tgeneric=0\tnothing=0\n\
             cjk\tchars=3\tpage-local=0\tpage=0\tpage-missing=0\tpage-not-fetched=0\tsystem=3\tgeneric=0\tnothing=0\n"
        ),
        "{text}"
    );
}
