// 10th survey (docs/compat-survey10.md): the API scan over served cache
// entries and the element counts, on hand-written inputs.

#[allow(dead_code)] // shared with examples/compat_probe.rs, which uses the rest
#[path = "../examples/compat_support/platform_refs.rs"]
mod platform_refs;

use mb_page::{
    html,
    net::{RequestKind, SurveyCacheStats, SurveyServed, Url},
};
use platform_refs::{APIS, frame_host, scan_served, tags};

fn served(kind: RequestKind, url: &str, key: &str) -> SurveyServed {
    SurveyServed {
        kind,
        url: Url::parse(url).unwrap(),
        key: key.into(),
    }
}

fn api_row<'a>(refs: &'a platform_refs::ApiRefs, name: &str) -> &'a (usize, usize, String) {
    let index = APIS.iter().position(|(n, _, _)| *n == name).unwrap();
    &refs.per_api[index]
}

#[test]
fn scan_counts_each_served_script_once_and_skips_other_kinds() {
    let dir = std::env::temp_dir().join(format!("mb-survey10-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("a.body"),
        "if(window.MediaSource&&MediaSource.isTypeSupported(t)){v.canPlayType(t)}",
    )
    .unwrap();
    std::fs::write(
        dir.join("doc.body"),
        "<script>c.getContext(\"webgl\")||c.getContext('2d')</script>",
    )
    .unwrap();
    // A stylesheet naming an API is not a script.
    std::fs::write(dir.join("css.body"), "/* MediaSource */").unwrap();
    let stats = SurveyCacheStats {
        served: vec![
            served(RequestKind::Document, "https://a.test/page?x=1", "doc"),
            served(RequestKind::Script, "https://a.test/a.js?v=2", "a"),
            // the same entry served twice (a hit after the recording)
            served(RequestKind::Script, "https://a.test/a.js?v=2", "a"),
            served(RequestKind::Css, "https://a.test/s.css", "css"),
            // an entry the cache dir doesn't hold
            served(RequestKind::Script, "https://a.test/gone.js", "gone"),
        ],
        ..SurveyCacheStats::default()
    };
    let refs = scan_served(&stats, Some(&dir)).unwrap();
    assert_eq!(refs.bodies, 2);
    assert_eq!(
        api_row(&refs, "MediaSource"),
        &(1, 2, "https://a.test/a.js".into())
    );
    assert_eq!(api_row(&refs, "canPlayType").0, 1);
    assert_eq!(
        api_row(&refs, "webgl"),
        &(1, 1, "https://a.test/page".into())
    );
    assert_eq!(api_row(&refs, "canvas2d").0, 1);
    assert_eq!(api_row(&refs, "Worker").0, 0);
    // Missing = named and none/stub, in table order; present APIs never.
    assert_eq!(
        refs.missing_names(),
        vec!["MediaSource", "canPlayType", "webgl", "canvas2d"]
    );
    assert!(
        refs.render()
            .contains("MediaSource\tnone\t1\t2\thttps://a.test/a.js\n")
    );
    assert!(scan_served(&stats, None).is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tags_count_media_frames_and_shadow_hosts() {
    let document = html::parse(
        "<!doctype html><html><body>\
         <video></video><canvas></canvas><canvas></canvas>\
         <iframe src=\"https://www.YouTube.com/embed/x?a=1\"></iframe>\
         <iframe src=\"/PostView.naver\"></iframe><iframe></iframe>\
         <template><video></video></template>\
         </body></html>",
    )
    .unwrap();
    let tags = tags(&document);
    assert_eq!(tags.count("video"), 1, "template contents are not counted");
    assert_eq!(tags.count("canvas"), 2);
    assert_eq!(tags.count("iframe"), 3);
    assert_eq!(tags.count("embed"), 0);
    assert_eq!(
        tags.frame_hosts_column(),
        "(none):1,(relative):1,www.youtube.com:1"
    );
}

#[test]
fn frame_host_names_the_host_or_the_kind() {
    assert_eq!(frame_host(""), "(none)");
    assert_eq!(frame_host("about:blank"), "about:");
    assert_eq!(
        frame_host("https://WWW.YouTube.com/embed/x?a=1"),
        "www.youtube.com"
    );
    assert_eq!(frame_host("//blog.naver.com/PostList"), "blog.naver.com");
    assert_eq!(frame_host("/PostView.naver"), "(relative)");
}
