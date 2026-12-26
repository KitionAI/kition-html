//! Regression (`regressions/issue-letters-beside-chinese`): whatever families a text names, what none
//! of them draws is drawn by the kit's sans-serif, in the text's own weight and slant, also once a
//! page has a Chinese face. The kit's has no letters or digits, only the box for a missing one; the
//! one made here has boxes for them. A test binary of its own, in one test: added fonts are the
//! process's.
#![allow(clippy::unwrap_used)]

mod common;

use kition_fontbook::testing::TestFont;
use kition_html_kit::{HtmlDocument, add_font};
use kition_kit::KitDocument;

/// Lists whose families the kit has no face for.
const LISTS: [&str; 8] =
    ["serif", "monospace", "cursive", "fantasy", "system-ui", "No Such Family", "No Such Family, serif", "No Such Family, Nor This One"];

/// A page's text, a length in its digits' width and its text on a canvas and in an SVG image, all
/// `marked`.
fn drawn(families: &str, marked: &str) -> [Vec<u8>; 3] {
    let plain = marked.replace("<b>", "").replace("</b>", "").replace("<i>", "").replace("</i>", "");
    [
        format!("<p style=\"font-family:{families}\">{marked}</p><p style=\"font-family:{families};width:9ch;height:20px;background:#000\"></p>"),
        format!(
            "<canvas width=600 height=120></canvas><script>{{const c=document.querySelector('canvas').getContext('2d');c.font='36px {families}';c.fillText('{plain}',0,44);c.font='italic bold 36px {families}';c.fillText('{plain}',0,94)}}</script>"
        ),
        format!("<svg width=600 height=60 viewBox=\"0 0 600 60\"><text y=44 font-size=36 font-family=\"{families}\">{plain}</text></svg>"),
    ]
    .map(|body| {
        let source = format!("<!doctype html><style>body{{margin:0;background:#fff}}p{{margin:0;font-size:36px}}</style>{body}");
        let mut page = HtmlDocument::open("letters.html", source.as_bytes()).unwrap();
        page.set_viewport(600, 120, false).unwrap();
        page.render(0.0, 0.0, 1.0, 600, 120).unwrap()
    })
}

#[test]
fn letters_and_digits_no_named_family_has_are_the_sans_serifs() {
    common::give_inter();
    let letters = "Report <b>bold</b> <i>slanted</i> 2026";
    let inter = drawn("Inter", letters);
    let all_alike = |when: &str| {
        for list in LISTS {
            assert!(drawn(list, letters) == inter, "{list}, {when}");
        }
    };
    all_alike("without a Chinese face");
    let mixed = "Report 中文 2026 年 (12.5%)";
    let boxes = drawn("Inter", mixed);

    assert_eq!(add_font(&TestFont::new("Test Fallback").chars("中文年").advance(1000).build()), 1);
    assert!(drawn("Inter", letters) == inter);
    all_alike("with one");
    let chinese = drawn("Inter", mixed);
    assert!(chinese.iter().zip(&boxes).all(|(now, before)| now != before), "the Chinese face draws");
    for list in LISTS {
        assert!(drawn(list, mixed) == chinese, "{list}");
    }
}
