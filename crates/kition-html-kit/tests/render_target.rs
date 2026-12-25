//! `file.render` draws the page to the end of its content, within a limit. With `target: {path}` it
//! draws one element of the page with a margin, wherever on the page
//! it is, and a missing file's diagnostic names the element that asks for it in the same form.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

mod common;

use base64::Engine as _;
use kition_html_kit::HtmlDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

const PAGE: &str = "<!doctype html><html><head><title>Rows</title><style>body{margin:0;background:#fff}div{width:100px;height:40px;margin:16px}\
#red{background:#f00}#far{background:#00f;margin-top:3000px}#none{display:none}</style></head>\
<body><div id=\"red\"></div><div id=\"none\"><img src=\"hidden.png\"></div><div id=\"far\"></div>\
<p><img src=\"one.png\" width=\"40\" height=\"20\"><img src=\"two.png\" width=\"40\" height=\"20\"></p></body></html>";

fn page() -> HtmlDocument {
    common::give_inter();
    HtmlDocument::open("Rows.html", PAGE.as_bytes()).unwrap()
}

/// The picture's size, its scale, and its pixels.
fn draw(params: Value) -> Result<(u32, u32, f64, Vec<u8>), String> {
    decoded(&page().execute("file.render", params)?)
}

fn decoded(answer: &Value) -> Result<(u32, u32, f64, Vec<u8>), String> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(answer["png"].as_str().unwrap()).unwrap();
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().unwrap();
    let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut rgba).unwrap();
    assert_eq!((answer["pixelWidth"].as_u64(), answer["pixelHeight"].as_u64()), (Some(info.width.into()), Some(info.height.into())));
    Ok((info.width, info.height, answer["scale"].as_f64().unwrap(), rgba))
}

fn at(picture: &(u32, u32, f64, Vec<u8>), x: u32, y: u32) -> [u8; 4] {
    let start = ((y * picture.0 + x) * 4) as usize;
    picture.3[start..start + 4].try_into().unwrap()
}

#[test]
fn an_element_is_drawn_with_a_margin_wherever_it_is() {
    for (path, color) in [("#red", [255, 0, 0, 255]), ("#far", [0, 0, 255, 255])] {
        for (extra, size, scale) in [(json!({}), (132, 72), 1.0), (json!({ "scale": 2 }), (264, 144), 2.0), (json!({ "maxSize": 66 }), (66, 36), 0.5)]
        {
            let mut params = extra;
            params["target"] = json!({ "path": path });
            let picture = draw(params.clone()).unwrap();
            assert_eq!((picture.0, picture.1, picture.2), (size.0, size.1, scale), "{params}");
            assert_eq!(at(&picture, size.0 / 2, size.1 / 2), color, "{params}: the element");
            assert_eq!(at(&picture, 1, 1), [255, 255, 255, 255], "{params}: the margin");
        }
    }
}

#[test]
fn a_missing_file_names_its_element_and_the_element_is_drawn() {
    let found: Vec<(String, Option<String>)> = page().check().into_iter().map(|it| (it.message, it.target.path)).collect();
    let of = |file: &str| found.iter().find(|(message, _)| message.contains(file)).unwrap_or_else(|| panic!("{file}: {found:?}")).1.clone();
    assert_eq!(of("one.png").as_deref(), Some("html > body > p > img:nth-of-type(1)"));
    assert_eq!(of("two.png").as_deref(), Some("html > body > p > img:nth-of-type(2)"));
    assert!(
        found.iter().all(|(message, path)| !message.contains("hidden.png") || path.is_none()),
        "an element that is not drawn is no target: {found:?}"
    );
    let picture = draw(json!({ "target": { "path": of("one.png") } })).unwrap();
    assert_eq!((picture.0, picture.1), (56, 52));
}

#[test]
fn a_target_that_is_not_drawn_is_refused() {
    for (target, code) in [
        (json!({ "path": "#gone" }), "not-found: "),
        (json!({ "path": "title" }), "not-found: "),
        (json!({ "path": "#none img" }), "not-found: "),
        (json!({ "path": "p >" }), "invalid-params: "),
        (json!({ "path": "" }), "invalid-params: "),
        (json!({}), "path"),
        (json!({ "page": 1 }), "page"),
    ] {
        let error = draw(json!({ "target": target })).unwrap_err();
        assert!(error.contains(code), "{target}: {error}");
    }
}

/// A page of `height` CSS pixels whose last 20 are green.
fn tall(height: u32) -> HtmlDocument {
    common::give_inter();
    let source = format!(
        "<!doctype html><style>body{{margin:0;background:#fff}}#top{{height:{}px}}#end{{height:20px;background:#0f0}}</style><div id=top></div><div id=end></div>",
        height - 20
    );
    HtmlDocument::open("Tall.html", source.as_bytes()).unwrap()
}

#[test]
fn a_page_is_drawn_to_the_end_of_its_content() {
    common::give_inter();
    for (height, scale) in [(1500, 1.0), (1500, 2.0), (700, 0.5)] {
        let answer = tall(height).execute("file.render", json!({ "scale": scale })).unwrap();
        let picture = decoded(&answer).unwrap();
        let size = |side: u32| (f64::from(side) * scale).round() as u32;
        assert_eq!((picture.0, picture.1), (size(640), size(height)), "{height} at {scale}");
        assert_eq!(at(&picture, 5, picture.1 - 2), [0, 255, 0, 255], "{height} at {scale}: the page's end");
        assert_eq!(at(&picture, 5, size(100)), [255, 255, 255, 255], "{height} at {scale}");
        assert!(answer.get("page").is_none(), "all of it is shown");
    }
    // A short page is its viewport; a wide one is drawn to its right edge.
    let short = decoded(&tall(100).execute("file.render", json!({})).unwrap()).unwrap();
    assert_eq!((short.0, short.1), (640, 480));
    let wide = "<!doctype html><style>body{margin:0}div{width:1000px;height:10px;background:#f00}</style><div></div>";
    let wide = decoded(&HtmlDocument::open("Wide.html", wide.as_bytes()).unwrap().execute("file.render", json!({})).unwrap()).unwrap();
    assert_eq!((wide.0, wide.1), (1000, 480));
    assert_eq!(at(&wide, 998, 5), [255, 0, 0, 255]);
}

#[test]
fn a_very_long_page_is_cut_and_says_how_long_it_is() {
    let mut doc = tall(20_000);
    for (params, size) in [(json!({}), (640, 2880)), (json!({ "scale": 2 }), (1280, 5760)), (json!({ "maxSize": 288 }), (64, 288))] {
        let answer = doc.execute("file.render", params.clone()).unwrap();
        assert_eq!((answer["pixelWidth"].as_u64(), answer["pixelHeight"].as_u64()), (Some(size.0), Some(size.1)), "{params}");
        assert_eq!(answer["page"], json!({ "width": 640, "height": 20_000 }), "{params}");
    }
    let end = decoded(&doc.execute("file.render", json!({ "target": { "path": "#end" } })).unwrap()).unwrap();
    assert_eq!(at(&end, 100, 20), [0, 255, 0, 255], "what is beyond is drawn as a target");
}
