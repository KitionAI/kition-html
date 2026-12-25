//! Regression: the editor and the MP4 showed the first 640 x 480 pixels of a page and nothing
//! below. The page is as large as its content, the editor draws the part looked at, and a movie
//! shows the page to its end.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use kition_html_kit::HtmlDocument;
use kition_kit::KitDocument;
use kition_media_playback::VideoClock;
use serde_json::{Value, json};

const GREEN: [u8; 4] = [0, 255, 0, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];

/// A page of `height` CSS pixels whose last 20 are green.
fn tall(height: u32, script: &str) -> HtmlDocument {
    common::give_inter();
    let source = format!(
        "<!doctype html><style>body{{margin:0;background:#fff}}#top{{height:{}px}}#end{{height:20px;background:#0f0}}</style><div id=top></div><div id=end></div><script>{script}</script>",
        height - 20
    );
    HtmlDocument::open("Tall.html", source.as_bytes()).unwrap()
}

fn pixel(rgba: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let at = (y as usize * width as usize + x as usize) * 4;
    rgba[at..at + 4].try_into().unwrap()
}

#[test]
fn the_editor_shows_a_page_to_its_end() {
    let page = tall(1500, "");
    assert_eq!((page.width(), page.height()), (640, 1500));
    for scale in [1.0, 2.0] {
        let shown = page.render(0.0, 1470.0, scale, 40, 40).unwrap();
        assert_eq!(pixel(&shown, 40, 5, 5), WHITE, "{scale}");
        let end = page.render(0.0, 1485.0, scale, 40, 10).unwrap();
        assert_eq!(pixel(&end, 40, 5, 5), GREEN, "{scale}");
    }
    // The whole page, reduced.
    let whole = page.render(0.0, 0.0, 0.25, 160, 375).unwrap();
    assert_eq!((pixel(&whole, 160, 5, 100), pixel(&whole, 160, 5, 373)), (WHITE, GREEN));
    let area = page.render_area(0, 1400, 640, 1500, 64, 10).unwrap();
    assert_eq!((pixel(&area, 64, 5, 5), pixel(&area, 64, 5, 9)), (WHITE, GREEN));
    // Beyond the page there is nothing.
    assert_eq!(pixel(&page.render(0.0, 1495.0, 1.0, 10, 20).unwrap(), 10, 5, 15)[3], 0);
}

#[test]
fn a_part_of_the_page_is_the_same_wherever_it_is_drawn_from() {
    common::give_inter();
    let lines: String = (0..120).map(|line| format!("<p>Line {line} of a long page</p>")).collect();
    let page = HtmlDocument::open("Lines.html", format!("<!doctype html><body>{lines}").as_bytes()).unwrap();
    assert!(page.height() > 2000, "{}", page.height());
    for scale in [1.0, 1.5] {
        let row = |rgba: &[u8], from: usize| rgba[from * 200 * 4..(from + 60) * 200 * 4].to_vec();
        let far = page.render(0.0, 1200.0, scale, 200, 120).unwrap();
        let near = page.render(0.0, 1200.0 + 60.0 / scale, scale, 200, 120).unwrap();
        assert!(far.as_chunks::<4>().0.iter().any(|pixel| pixel[0] < 128), "text at {scale}");
        assert!(row(&far, 60) == row(&near, 0), "the same rows at {scale}");
    }
}

#[test]
fn the_size_follows_edits_and_scripts() {
    common::give_inter();
    let mut page = tall(1500, "setTimeout(()=>document.getElementById('end').style.height='900px',400)");
    page.execute("preview.advance", json!({ "duration": 500 })).unwrap();
    assert_eq!(page.height(), 2380, "a script made it longer");
    page.execute("file.setSource", json!({ "source": "<p>Short</p>" })).unwrap();
    assert_eq!((page.width(), page.height()), (640, 480), "at least the viewport it is laid out in");
    page.execute("edit.undo", json!({})).unwrap();
    assert_eq!(page.height(), 1500);
    // A host that sets a viewport is shown that viewport.
    page.set_viewport(300, 200, false).unwrap();
    assert_eq!((page.width(), page.height()), (300, 200));
    let wide = HtmlDocument::open("Wide.html", b"<!doctype html><style>body{margin:0}div{width:1000px;height:9px}</style><div></div>").unwrap();
    assert_eq!((wide.width(), wide.height()), (1000, 480));
}

#[test]
fn a_page_of_any_length_is_drawn() {
    let page = tall(150_000, "");
    assert_eq!(page.height(), 150_000);
    assert_eq!(pixel(&page.render(0.0, 149_990.0, 2.0, 40, 10).unwrap(), 40, 5, 5), GREEN);
    // All of it at once: more pixels than one picture may have, so a smaller one is reduced further.
    let whole = page.render(0.0, 0.0, 0.01, 6, 1500).unwrap();
    assert_eq!(pixel(&whole, 6, 3, 700), WHITE);
    assert_eq!(tall(1_000_000, "").height(), 200_000, "a page is cut somewhere");
}

#[test]
fn a_press_far_down_the_page_reaches_it() {
    let mut page = tall(1500, "document.getElementById('end').onclick=event=>event.target.style.background='#ff0000'");
    assert!(page.element_at(5.0, 1490.0).unwrap().is_some_and(|found| found.contains("\"div\"")));
    assert_eq!(page.execute("preview.click", json!({ "x": 5, "y": 1490 })).unwrap()["changed"], true);
    assert_eq!(pixel(&page.render(0.0, 1485.0, 1.0, 10, 10).unwrap(), 10, 5, 5), [255, 0, 0, 255]);
}

fn movie(page: &HtmlDocument, options: Value) -> VideoClock {
    VideoClock::open(page.export("mp4", &options).unwrap().into()).unwrap()
}

#[test]
fn a_movie_shows_the_page_to_its_end() {
    let mut video = movie(&tall(700, ""), json!({ "fps": 2, "duration": 500 }));
    let picture = video.at(0.0).unwrap();
    assert_eq!((picture.width, picture.height), (640, 700));
    let end = pixel(&picture.rgba, 640, 300, 692);
    assert!(end[1] > 240 && end[0] < 16 && end[2] < 16, "{end:?}");
    // As much of a longer one as a picture of it shows.
    let mut video = movie(&tall(9000, ""), json!({ "fps": 2, "duration": 500 }));
    let picture = video.at(0.0).unwrap();
    assert_eq!((picture.width, picture.height), (640, 2880));
    // More pictures than a movie may hold says what to lower.
    let refused = tall(9000, "").export("mp4", &json!({ "fps": 30, "duration": 60_000 })).unwrap_err();
    assert!(refused.contains("reduce the duration or frame rate") && refused.contains("640 x 2880"), "{refused}");
}

#[test]
fn a_movie_plays_css_animations() {
    common::give_inter();
    let page = "<!doctype html><style>body{margin:0}@keyframes turn{from{background:#ff0000}to{background:#0000ff}}div{height:480px;animation:turn 1s linear forwards}</style><div></div>";
    let mut video = movie(&HtmlDocument::open("Turn.html", page.as_bytes()).unwrap(), json!({ "fps": 4, "duration": 1250 }));
    for (time, red, blue) in [(0.0, 255, 0), (0.5, 128, 128), (1.0, 0, 255)] {
        let found = pixel(&video.at(time).unwrap().rgba, 640, 300, 200);
        assert!(found[0].abs_diff(red) <= 12 && found[2].abs_diff(blue) <= 12, "{time}: {found:?}");
    }
}
