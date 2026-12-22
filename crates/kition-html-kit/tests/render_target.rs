//! `file.render {target: {path}}` draws one element of the page with a margin, wherever on the page
//! it is, and a missing file's diagnostic names the element that asks for it in the same form.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use base64::Engine as _;
use kition_html_kit::HtmlDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

const PAGE: &str = "<!doctype html><html><head><title>Rows</title><style>body{margin:0;background:#fff}div{width:100px;height:40px;margin:16px}\
#red{background:#f00}#far{background:#00f;margin-top:3000px}#none{display:none}</style></head>\
<body><div id=\"red\"></div><div id=\"none\"><img src=\"hidden.png\"></div><div id=\"far\"></div>\
<p><img src=\"one.png\" width=\"40\" height=\"20\"><img src=\"two.png\" width=\"40\" height=\"20\"></p></body></html>";

fn page() -> HtmlDocument {
    HtmlDocument::open("Rows.html", PAGE.as_bytes()).unwrap()
}

/// The picture's size, its scale, and its pixels.
fn draw(params: Value) -> Result<(u32, u32, f64, Vec<u8>), String> {
    let answer = page().execute("file.render", params)?;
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
