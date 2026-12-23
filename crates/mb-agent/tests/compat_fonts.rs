// The font report of the compat probe (docs/font-family.md), on hand-written
// style sheets and pages.

#[allow(dead_code)] // shared with examples/compat_probe.rs, which uses the rest
#[path = "../examples/compat_support/fonts.rs"]
mod fonts;

use fonts::{Chars, Known, Leads, Sheet, faces, render, text_by_list};
use mb_page::{css, html, net::Url, style};

const LINKED: &str = r#"
    @font-face { font-family: "Body Face"; src: url(body.ttf) }
    @font-face { font-family: Icons; src: url(icons.eot?#iefix) format("embedded-opentype"),
                 url("icons.ttf") format("truetype") }
    @font-face { font-family: 'Modern'; src: local("Modern"), url(modern.woff2) format("woff2") }
    @font-face { font-family: Versioned; src: url(v.ttf?v=4.7.0) }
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
        page: list(&["Body Face", "icomoon"]),
        system: list(&["Arial"]),
        system_faces: list(&["ArialMT", "FiraSans-Medium"]),
    }
}

#[test]
fn faces_say_what_the_engine_asks_for() {
    let rows: Vec<_> = known()
        .faces
        .into_iter()
        .map(|f| (f.family, f.fetched, f.sources.join(",")))
        .collect();
    let row = |family: &str, file: Option<&str>, sources: &str| {
        (family.to_string(), file.map(String::from), sources.into())
    };
    assert_eq!(
        rows,
        [
            row("Body Face", Some("body.ttf"), "ttf"),
            row("Icons", Some("icons.ttf"), "eot?query,ttf"),
            row("Modern", None, "local,woff2"),
            row("Versioned", None, "ttf?query"),
            row("Inline", None, "ttf"),
            row("Scripted", None, "ttf"),
        ]
    );
    let commented = r#"q::before{content:"\""} /* @font-face{font-family:Off;src:url(o.ttf)} */
        [accept="image/*"]{color:red}
        @font-face{src:url('a/*font-family:b.ttf');font-family:On} /* unclosed"#;
    let rows: Vec<_> = faces(commented, Sheet::Linked)
        .into_iter()
        .map(|f| (f.family, f.fetched))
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
        (&["Icons"], Leads::PageOtherName, "Icons"),
        (&["Modern", "Arial"], Leads::PageNotFetched, "Modern"),
        (&["Inline"], Leads::PageNotFetched, "Inline"),
        (&["Scripted"], Leads::PageNotFetched, "Scripted"),
        // A page's own file by its inner name is no font of the machine.
        (&["icomoon"], Leads::Nothing, ""),
        (&["Nobody", "ARIAL", "serif"], Leads::System, "ARIAL"),
        (&["Nobody", "sans-serif"], Leads::Generic, "sans-serif"),
        (&["Nobody"], Leads::Nothing, ""),
        (&[], Leads::Nothing, ""),
    ] {
        assert_eq!(known.leads(&list(names)), (leads, name), "{names:?}");
    }
}

#[test]
fn a_rule_whose_local_font_the_machine_has_needs_no_file() {
    let mut known = known();
    let mut leads = |src: &str| {
        let css = format!("@font-face{{font-family:Fira;src:{src}}}");
        known.faces = faces(&css, Sheet::Linked);
        known.leads(&list(&["Fira"])).0
    };
    for src in [
        "local('Fira Sans Medium'), url(f.woff2)",
        "local(No Such), local(FiraSans-Medium), url(f.ttf)",
        "local(\"Arial\"), url(f.woff2)",
        // The last `src` counts.
        "url(f.eot); src: local(FiraSans-Medium), url(data:x;base64,aa)",
    ] {
        assert_eq!(leads(src), Leads::PageLocal, "{src}");
    }
    for src in [
        "local(Fira Sans), url(f.woff2)",
        "url(f.woff2), local(FiraSans-Medium)",
        "local(FiraSans-Medium); font-weight: 500; SRC : url(f.woff2)",
    ] {
        assert_eq!(leads(src), Leads::PageNotFetched, "{src}");
    }
    // Only `local()`: without that font the list goes on.
    assert_eq!(leads("local(Fira Sans)"), Leads::Nothing);
    assert_eq!(leads("local(FiraSans-Medium)"), Leads::PageLocal);
    assert_eq!(leads("url(f.eot); src: local(Fira Sans)"), Leads::Nothing);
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
            "fonts\tchars=17\tpage-local=0\tpage=0\tpage-other-name=7\tpage-wrong-address=0\tpage-not-fetched=0\tsystem=10\tgeneric=0\tnothing=0\n\
             cjk\tchars=3\tpage-local=0\tpage=0\tpage-other-name=0\tpage-wrong-address=0\tpage-not-fetched=0\tsystem=3\tgeneric=0\tnothing=0\n"
        ),
        "{text}"
    );
}

#[test]
fn a_relative_file_of_a_sheet_in_another_folder_is_asked_for_at_the_wrong_address() {
    // The engine resolves against the document.
    let document = Url::parse("https://a.test/post/1").unwrap();
    let wrong = |css: &str, sheet: &str| {
        let mut face = faces(css, Sheet::Linked).remove(0);
        let file = face.fetched.clone().unwrap();
        let asked = document.resolve(&file).unwrap().to_string();
        face.note_address(sheet, &[asked]);
        face.wrong_address
    };
    let relative = "@font-face{font-family:F;src:url(../fonts/f.ttf)}";
    let absolute = "@font-face{font-family:F;src:url(https://cdn.test/f.ttf)}";
    assert!(wrong(relative, "https://a.test/static/css/site.css"));
    assert!(wrong(relative, "https://cdn.test/css/site.css"));
    assert!(!wrong(relative, "https://a.test/css/site.css"));
    assert!(!wrong(absolute, "https://a.test/static/css/site.css"));
    // An absolute address can't be the wrong one, asked for or not.
    let mut face = faces(absolute, Sheet::Linked).remove(0);
    face.note_address("https://a.test/static/css/site.css", &[]);
    assert!(!face.wrong_address);

    let mut known = known();
    known.faces[1].wrong_address = true;
    let icons = list(&["Icons"]);
    assert_eq!(known.leads(&icons).0, Leads::PageWrongAddress);
}
