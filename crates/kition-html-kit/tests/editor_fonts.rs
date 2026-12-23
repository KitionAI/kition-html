//! Regression: Chinese, Japanese and Korean drew as boxes, since the editor gave the engine no face
//! but Inter. A page that needs one says so (`wantsFonts`), and the two faces the kit ships draw it.
//! One test: added fonts are the process's, so its steps must not interleave.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};

use kition_html_kit::{HtmlDocument, add_font, wants_fonts};
use kition_kit::KitDocument;

const REPO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
/// The faces kept back until they are needed, in the editor's order (`web/src/fonts.ts`).
const FACES: [&str; 2] = ["droid-sans-fallback/DroidSansFallbackFull.ttf", "nanum-gothic/NanumGothic-Regular.ttf"];

fn face(name: &str) -> Vec<u8> {
    let fonts = std::env::var_os("KITION_FONTS_DIR").map(PathBuf::from).unwrap_or_else(|| Path::new(REPO).join("../kition-fonts"));
    std::fs::read(fonts.join("fonts").join(name))
        .unwrap_or_else(|error| panic!("{name}: {error} (needs the kition-fonts checkout; set KITION_FONTS_DIR)"))
}

/// The picture of one line of `text`.
fn drawn(text: &str) -> Vec<u8> {
    let html = format!("<!doctype html><style>body{{margin:8px;font:40px/56px Inter}}</style>{text}");
    HtmlDocument::open("Text.html", html.as_bytes()).unwrap().render(0.0, 0.0, 1.0, 320, 80).unwrap()
}

#[test]
fn a_page_with_text_inter_lacks_asks_for_the_faces_that_have_it() {
    let (chinese, korean) = ("\u{4e2d}\u{6587}", "\u{d55c}\u{ae00}");
    let latin = drawn("Hello");
    assert!(!wants_fonts(), "Inter has every letter");
    let box_of = |text: &str| {
        let picture = drawn(text);
        assert!(wants_fonts(), "{text} wants a face");
        assert!(!wants_fonts(), "asking clears it");
        picture
    };
    let (no_chinese, no_korean) = (box_of(chinese), box_of(korean));
    assert!(no_chinese == no_korean, "both are boxes");

    assert_eq!(add_font(&face(FACES[0])), 1);
    let with_chinese = drawn(chinese);
    assert!(!wants_fonts() && with_chinese != no_chinese, "Chinese is drawn");
    drawn(korean);
    assert!(wants_fonts(), "Korean still wants a face");

    assert_eq!(add_font(&face(FACES[1])), 1);
    let with_korean = drawn(korean);
    assert!(!wants_fonts() && with_korean != no_korean, "Korean is drawn");
    assert!(drawn(chinese) == with_chinese, "Chinese keeps its face");
    assert!(drawn("Hello") == latin, "and Latin keeps Inter");

    // The editor serves the same files, in the same order, and the headless kit has them built in.
    let (listed, copied, built) = (
        std::fs::read_to_string(Path::new(REPO).join("web/src/fonts.ts")).unwrap(),
        std::fs::read_to_string(Path::new(REPO).join("web/scripts/build-engine.sh")).unwrap(),
        std::fs::read_to_string(Path::new(REPO).join("apps/kition-html/build.rs")).unwrap(),
    );
    let mut after = 0;
    for name in FACES {
        let file = name.rsplit('/').next().unwrap();
        let at = listed.find(file).unwrap_or_else(|| panic!("web/src/fonts.ts lists {file}"));
        assert!(at > after, "{file} comes in its order");
        after = at;
        assert!(copied.contains(name) && built.contains(name), "{name} ships");
    }
}
