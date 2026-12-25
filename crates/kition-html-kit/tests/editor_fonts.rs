//! Regression: Chinese, Japanese and Korean drew as boxes, since the editor gave the engine no face
//! but Inter. A page that needs one asks for its file (`packageResources`), and the two faces the kit
//! brings draw it. One test: added fonts are the process's, so its steps must not interleave.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};

use kition_html_engine::package;
use kition_html_kit::HtmlDocument;
use kition_kit::KitDocument;

const REPO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// The font files a document needs of the kit's package, by name.
trait FontsWanted {
    fn fonts_wanted(&self) -> Vec<String>;
}

impl FontsWanted for HtmlDocument {
    fn fonts_wanted(&self) -> Vec<String> {
        font_files(self.package_resources())
    }
}

fn font_files(paths: Vec<String>) -> Vec<String> {
    paths.iter().map(|path| kition_kit::resources::file_of(kition_kit::resources::FONTS, path).expect("a font of the package").to_owned()).collect()
}

/// Gives the engine a font file of the kit's package: whether it has something new.
fn give_font(file: &str, bytes: Vec<u8>) -> bool {
    HtmlDocument::add_package_resource(&format!("{}/{file}", kition_kit::resources::FONTS), bytes)
}

const INTER: &str = "inter/Inter-Variable.ttf";
/// The faces kept back until they are needed, in the engine's order (`package.rs`).
const FACES: [&str; 2] = ["droid-sans-fallback/DroidSansFallbackFull.ttf", "nanum-gothic/NanumGothic-Regular.ttf"];
const NONE: [&str; 0] = [];

fn face(name: &str) -> Vec<u8> {
    let fonts = std::env::var_os("KITION_RESOURCES_DIR").map(PathBuf::from).unwrap_or_else(|| Path::new(REPO).join("../kition-resources"));
    std::fs::read(fonts.join("fonts").join(name))
        .unwrap_or_else(|error| panic!("{name}: {error} (needs the kition-resources checkout; set KITION_RESOURCES_DIR)"))
}

fn give(name: &str) {
    assert!(give_font(name, face(name)), "{name}");
}

/// The kit's fonts are files still to come, but Inter, which every page asks for first.
fn after_inter_came() {
    package::fonts_from_package();
    give(INTER);
}

fn page(text: &str) -> HtmlDocument {
    let html = format!("<!doctype html><style>body{{margin:8px;font:40px/56px Inter}}</style>{text}");
    HtmlDocument::open("Text.html", html.as_bytes()).unwrap()
}

/// The picture of one line of `text`, and the files the page asks for.
fn drawn(text: &str) -> (Vec<u8>, Vec<String>) {
    let page = page(text);
    let asked = page.fonts_wanted();
    (page.render(0.0, 0.0, 1.0, 320, 80).unwrap(), asked)
}

#[test]
fn a_page_with_text_inter_lacks_asks_for_the_faces_that_have_it() {
    let (chinese, korean) = ("\u{4e2d}\u{6587}", "\u{d55c}\u{ae00}");
    after_inter_came();
    let (latin, asked) = drawn("Hello");
    assert_eq!(asked, NONE, "Inter has every letter");
    let (no_chinese, asked) = drawn(chinese);
    assert_eq!(asked, [FACES[0]], "{chinese} wants a face, before it is drawn");
    after_inter_came();
    let (no_korean, asked) = drawn(korean);
    assert_eq!(asked, [FACES[1]], "{korean} wants a face");
    assert!(no_chinese == no_korean, "both are boxes");

    // Whichever file came first, each text has its face; a page open then is drawn again.
    let open = page(chinese);
    assert!(open.render(0.0, 0.0, 1.0, 320, 80).unwrap() == no_chinese);
    give(FACES[1]);
    let (with_korean, asked) = drawn(korean);
    assert!(with_korean != no_korean, "Korean is drawn");
    assert_eq!(asked, [FACES[0]], "only the open page's Chinese wants a face");
    give(FACES[0]);
    let (with_chinese, asked) = drawn(chinese);
    assert!(asked.is_empty() && with_chinese != no_chinese, "Chinese is drawn");
    assert!(open.render(0.0, 0.0, 1.0, 320, 80).unwrap() == with_chinese);
    assert!(drawn(korean).0 == with_korean, "Korean keeps its face");
    assert!(drawn("Hello").0 == latin, "and Latin keeps Inter");

    // Text is found however the page writes it, in a script and a file it loads as well.
    for text in [
        "&#x4e2d;",
        "<style>p::before{content:'\\4e2d'}</style><p>x",
        "<p id=p>x<script>document.getElementById('p').textContent='\\u4e2d'</script>",
        "<p id=p>x<script>document.getElementById('p').textContent=String.fromCharCode(20013)</script>",
    ] {
        after_inter_came();
        let page = page(text);
        let asked = page.fonts_wanted();
        assert!(asked == [FACES[0]] || text.contains("fromCharCode"), "{text}: {asked:?}");
        page.render(0.0, 0.0, 1.0, 320, 80).unwrap();
        assert_eq!(page.fonts_wanted(), [FACES[0]], "{text}");
    }
    // What a script writes in a field or draws on a canvas is not in the page's text: both are asked for.
    for (tag, write) in [
        ("<input id=e>", "e.value=String.fromCharCode(20013)"),
        ("<canvas id=e width=200 height=60></canvas>", "const c=e.getContext('2d');c.font='40px Inter';c.fillText(String.fromCharCode(20013),5,45)"),
    ] {
        after_inter_came();
        let page = page(&format!("{tag}<script>const e=document.getElementById('e');{write}</script>"));
        assert_eq!(page.fonts_wanted(), NONE, "{tag}");
        page.render(0.0, 0.0, 1.0, 320, 80).unwrap();
        assert_eq!(page.fonts_wanted(), FACES, "{tag}");
    }
    after_inter_came();
    let mut loads = page("<link rel=stylesheet href='/assets/a.css'>x");
    assert_eq!(loads.fonts_wanted(), NONE);
    loads.set_resource("/assets/a.css".into(), "body::before{content:'\u{4e2d}'}".into()).unwrap();
    assert_eq!(loads.fonts_wanted(), [FACES[0]]);

    // A file that could not be read is not asked for again, and its text is boxes.
    assert!(!give_font(FACES[0], Vec::new()));
    let (without, asked) = drawn(chinese);
    assert!(asked.is_empty() && without == no_chinese);

    // The kit brings each, whoever runs the engine.
    let lock = std::fs::read_to_string(Path::new(REPO).join("resources.lock.json")).unwrap();
    for name in [INTER].iter().chain(&FACES) {
        assert!(lock.contains(&format!("\"fonts/{name}\"")), "{name} is listed");
    }
}
