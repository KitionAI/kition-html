//! The files a page links beside it (owner decision, 2026-12-03): the preview asks for the files of
//! the page's folder and below it that it does not have (`missingResources`), the editor reads them
//! from the workspace through the host and hands them back (`setResource` under `/cases/`), and the
//! page draws them. A reference that leaves the page's folder is never asked for; a file the editor
//! does not hand over stays reported missing.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kition_html_kit::{HtmlDocument, PAGE_FOLDER};
use kition_kit::KitDocument;

const W: u32 = 120;
const H: u32 = 40;
const GREEN: [u8; 3] = [23, 211, 97];

/// A 4×4 PNG in one colour, drawn by the engine itself.
fn green_png() -> Vec<u8> {
    let page = "<!doctype html><style>html,body{margin:0;background:#17d361}</style>";
    let options = kition_html_engine::RenderOptions { width: 4, height: 4, ..Default::default() };
    kition_html_engine::render(page, kition_html_engine::default_resources(), &options).unwrap().png().unwrap()
}

fn pixel(rgba: &[u8], x: u32, y: u32) -> [u8; 3] {
    let at = ((y * W + x) * 4) as usize;
    [rgba[at], rgba[at + 1], rgba[at + 2]]
}

const PAGE: &str = "<!doctype html><style>body{margin:0;display:flex}img{width:40px;height:40px;display:block}</style>\
    <img src=\"pics/dot%20one.png?v=2\"><img src=\"../dot.png\"><img src=\"missing.png\">";

#[test]
fn the_page_asks_only_for_files_of_its_folder_and_draws_those_handed_over() {
    let mut doc = HtmlDocument::open("page.html", PAGE.as_bytes()).unwrap();
    doc.set_viewport(W, H, false).unwrap();
    assert_eq!(doc.missing_resources(), vec!["/cases/missing.png".to_owned(), "/cases/pics/dot%20one.png".to_owned()]);
    let before = doc.render(0.0, 0.0, 1.0, W, H).unwrap();
    assert_ne!(pixel(&before, 20, 20), GREEN, "nothing is drawn before the file is handed over");

    doc.set_resource(format!("{PAGE_FOLDER}pics/dot%20one.png"), green_png()).unwrap();
    let after = doc.render(0.0, 0.0, 1.0, W, H).unwrap();
    assert_eq!(pixel(&after, 20, 20), GREEN, "the page's own file is drawn");
    assert_ne!(pixel(&after, 60, 20), GREEN, "a file above the page's folder is not drawn");
    assert_eq!(doc.missing_resources(), vec!["/cases/missing.png".to_owned()], "only the file not handed over is still asked for");
    let reported: Vec<String> = doc.check().into_iter().filter(|item| item.code == "html.resource-unavailable").map(|item| item.message).collect();
    assert!(reported.iter().any(|message| message.contains("`missing.png`")), "{reported:?}");
    assert!(reported.iter().any(|message| message.contains("https://kit.invalid/dot.png")), "the escaping path is still reported: {reported:?}");
    assert!(!reported.iter().any(|message| message.contains("dot%20one")), "{reported:?}");
}

#[test]
fn a_file_is_handed_over_only_inside_the_page_folder_or_the_assets() {
    let mut doc = HtmlDocument::open("page.html", PAGE.as_bytes()).unwrap();
    for path in ["/dot.png", "/cases/../dot.png", "/cases/./dot.png", "/cases/", "/cases//dot.png", "/elsewhere/dot.png", "cases/dot.png"] {
        assert!(doc.set_resource(path.into(), green_png()).is_err(), "{path} is refused");
    }
    doc.set_resource("/assets/dot.png".into(), green_png()).unwrap();
}
