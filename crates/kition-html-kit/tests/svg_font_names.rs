//! Regression (`regressions/issue-svg-font-name-case`): the family an SVG image's text names is found
//! whatever its case, as in HTML text and in CSS: a font of the kit, of the page and of the computer. A
//! test binary of its own: lent fonts are the process's.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use kition_fontbook::testing::TestFont;
use kition_html_kit::HtmlDocument;
use kition_kit::KitDocument;
use kition_kit::fonts::{FontFamilyEntry, FontFile};

const W: u32 = 360;
const H: u32 = 80;

/// How a page draws `text` in `family`, in an SVG image and as HTML text, with a font of its own.
fn drawn(family: &str) -> [Vec<u8>; 2] {
    let svg = format!(
        "<svg width=\"{W}\" height=\"{H}\" viewBox=\"0 0 {W} {H}\"><text x=\"8\" y=\"56\" font-size=\"40\" font-family=\"'{family}'\">Report</text></svg>"
    );
    let text = format!("<p style=\"font:40px '{family}'\">Report</p>");
    [svg, text].map(|body| {
        let html = format!("<!doctype html><style>body,p{{margin:0;background:#fff}}</style>{body}");
        let mut page = HtmlDocument::open("names.html", html.as_bytes()).unwrap();
        page.set_viewport(W, H, false).unwrap();
        page.set_resource("/assets/own.ttf".into(), TestFont::new("Own Écran").advance(900).build()).unwrap();
        page.render(0.0, 0.0, 1.0, W, H).unwrap()
    })
}

#[test]
fn an_svg_image_finds_a_family_whatever_the_case_of_its_name() {
    common::give_inter();
    let inter = drawn("Inter");
    HtmlDocument::set_font_families(&[FontFamilyEntry { font_family: "Lent Face".into(), local_names: Vec::new() }]);
    let lent = FontFile { bytes: TestFont::new("Lent Face").advance(300).build(), indices: Vec::new() };
    assert_eq!(HtmlDocument::add_fonts(vec![lent]), 1);
    for (name, others) in [("Own Écran", ["own écran", "OWN ÉCRAN"]), ("Lent Face", ["lent face", "LENT FACE"])] {
        let named = drawn(name);
        assert!(named[0] != inter[0], "{name} draws in an SVG image");
        assert!(named[1] != inter[1], "{name} draws as HTML text");
        for other in others {
            assert!(drawn(other) == named, "{other}");
        }
    }

    // The kit's Inter, beside a serif that draws text naming no family there is.
    let lora = include_bytes!("../../../conformance/assets/Lora-Variable.ttf");
    let svg = |family: &str| {
        let html = format!(
            "<!doctype html><style>body{{margin:0;background:#fff}}</style><svg width=\"{W}\" height=\"{H}\" viewBox=\"0 0 {W} {H}\"><text x=\"8\" y=\"56\" font-size=\"40\" font-family=\"{family}\">Report</text></svg>"
        );
        let mut page = HtmlDocument::open("names.html", html.as_bytes()).unwrap();
        page.set_viewport(W, H, false).unwrap();
        page.set_resource("/assets/lora.ttf".into(), lora.to_vec()).unwrap();
        page.render(0.0, 0.0, 1.0, W, H).unwrap()
    };
    assert!(svg("No Such Family") == svg("lora") && svg("Inter") != svg("Lora"));
    assert!(svg("INTER") == svg("Inter") && svg("inter") == svg("Inter"));
}
