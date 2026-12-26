//! Regressions of fonts that come after a page was laid out: what a click opened stays open when the
//! kit's own font comes (`regressions/issue-late-kit-font`), also in a page whose picture has text in a
//! font of the page's own (`regressions/issue-picture-in-the-pages-font`), a font the page brings later
//! takes the place of every other of its name (`regressions/issue-page-font-by-script`) when it can be
//! read (`regressions/issue-damaged-page-font`), and the longest movie follows the fonts and files its
//! layout has (`regressions/issue-movie-limit-of-its-layout`). A test binary of its own, one test at a
//! time: the kit's fonts are the process's.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use kition_fontbook::testing::TestFont;
use kition_html_engine::package;
use kition_html_kit::HtmlDocument;
use kition_kit::KitDocument;
use serde_json::json;

const W: u32 = 400;
const H: u32 = 400;
const REPO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

static FONTS: Mutex<()> = Mutex::new(());

/// The kit's fonts are files still to come, for as long as the answer lives.
fn no_font_came() -> MutexGuard<'static, ()> {
    let alone = FONTS.lock().unwrap_or_else(PoisonError::into_inner);
    package::fonts_from_package();
    alone
}

fn comes(file: &str, bytes: Vec<u8>) {
    assert!(HtmlDocument::add_package_resource(&format!("{}/{file}", kition_kit::resources::FONTS), bytes), "{file}");
}

fn inter_comes() {
    comes("inter/Inter-Variable.ttf", std::fs::read(Path::new(REPO).join("conformance/assets/Inter-Variable.ttf")).unwrap());
}

fn chinese_comes() {
    let file = "droid-sans-fallback/DroidSansFallbackFull.ttf";
    let resources = std::env::var_os("KITION_RESOURCES_DIR").map_or_else(|| Path::new(REPO).join("../kition-resources"), PathBuf::from);
    let bytes = std::fs::read(resources.join("fonts").join(file));
    comes(file, bytes.unwrap_or_else(|error| panic!("{file}: {error} (needs the kition-resources checkout; set KITION_RESOURCES_DIR)")));
}

fn page(body: &str) -> HtmlDocument {
    let source = format!("<!doctype html><style>body{{margin:0;background:#fff;font-size:40px}}p{{margin:0}}</style>{body}");
    let mut page = HtmlDocument::open("late.html", source.as_bytes()).unwrap();
    page.set_viewport(W, H, false).unwrap();
    page
}

fn pixels(page: &HtmlDocument) -> Vec<u8> {
    page.render(0.0, 0.0, 1.0, W, H).unwrap()
}

fn click(page: &mut HtmlDocument) {
    assert_eq!(page.execute("preview.click", json!({ "x": 20, "y": 20 })).unwrap()["changed"], true);
}

/// A button that a click brings text up with, a box ten digits wide, and `body`.
fn opens(body: &str) -> String {
    let button = "<button style=\"position:absolute;left:0;top:0;width:100px;height:40px\"></button>";
    let text =
        "<p id=late style=\"padding-top:50px;font-family:Inter\"></p><div style=\"width:10ch;height:9px;background:#000;font-family:Inter\"></div>";
    let script = "<script>document.querySelector('button').addEventListener('click',()=>{document.querySelector('#late').textContent='Report \\u4e2d\\u6587'})</script>";
    [button, text, body, script].concat()
}

/// A page of `body` a click opened something in, now.
fn clicked(body: &str) -> HtmlDocument {
    let mut page = page(&opens(body));
    click(&mut page);
    page
}

const PLAIN: &str = "<p style=\"font-family:Inter\">Text 标题</p><iframe style=\"border:0;width:300px;height:60px\" srcdoc=\"<p style='margin:0;font:40px Inter'>Text 标题</p>\"></iframe>";

/// Pictures without text.
const NO_TEXT: [&str; 2] = [
    "<svg width=\"40\" height=\"40\" style=\"display:block\"><rect width=\"40\" height=\"40\"/></svg>",
    "<canvas width=40 height=40 style=\"display:block\"></canvas><script>document.querySelector('canvas').getContext('2d').fillRect(0,0,40,40)</script>",
];

fn svg(text: &str) -> String {
    format!(
        "<svg width=\"400\" height=\"60\" viewBox=\"0 0 400 60\" style=\"display:block\"><text x=\"0\" y=\"44\" font-size=\"40\" font-family=\"Inter\">{text}</text></svg>"
    )
}

fn canvas(text: &str) -> String {
    format!(
        "<canvas width=400 height=60 style=\"display:block\"></canvas><script>{{const c=document.querySelector('canvas').getContext('2d');c.font='40px Inter';c.fillText('{text}',0,44)}}</script>"
    )
}

#[test]
fn what_a_click_opened_stays_when_the_kits_own_font_comes() {
    let _alone = no_font_came();
    let mut drawn = Vec::new();
    // What is there before Inter came, when a page has no font at all, and before the Chinese font.
    for font_comes in [inter_comes, chinese_comes] {
        let (open, nobody) = (clicked(PLAIN), page(&opens(PLAIN)));
        let beside = NO_TEXT.map(clicked);
        let before = [&open, &nobody].map(pixels);
        font_comes();
        let after = [&open, &nobody].map(pixels);
        assert!(after != before && after[0] == pixels(&clicked(PLAIN)), "as if the font had been there at the click");
        assert!(after[0] != after[1], "what the click opened is there");
        assert!(after[1] == pixels(&page(&opens(PLAIN))));
        for (open, body) in beside.iter().zip(NO_TEXT) {
            assert!(pixels(open) == pixels(&clicked(body)), "{body}");
        }
        drawn.push(after);
    }
    assert!(drawn[0] != drawn[1]);

    // A picture keeps the font it was drawn with: a page with text of one to set in the font that came
    // starts again, and stays as it is when another came.
    for picture in [svg, canvas] {
        for (text, starts_again) in [("Text", false), ("标题", true)] {
            package::fonts_from_package();
            inter_comes();
            let body = picture(text);
            let open = clicked(&body);
            pixels(&open);
            chinese_comes();
            let after = pixels(&open);
            assert!((after == pixels(&page(&opens(&body)))) == starts_again, "{body}");
            assert!((after == pixels(&clicked(&body))) != starts_again, "{body}");
        }
        // Before Inter came a picture has no font at all.
        package::fonts_from_package();
        let body = picture("Text");
        let open = clicked(&body);
        pixels(&open);
        inter_comes();
        assert!(pixels(&open) == pixels(&page(&opens(&body))), "{body}");
    }
}

/// Regression (issue-picture-in-the-pages-font): what a click opened in a page closed when Inter came,
/// though its canvas had its text drawn in a font of the page's own.
#[test]
fn a_picture_drawn_in_the_pages_own_font_starts_no_page_again() {
    let _alone = no_font_came();
    let own = TestFont::new("Anything").advance(1000).build();
    let drawing = |families: &str, text: &str, how: &str| {
        format!(
            "<style>@font-face{{font-family:Own;src:url(/assets/own.ttf)}}</style><canvas width=400 height=60 style=\"display:block\"></canvas><script>{{const c=document.querySelector('canvas').getContext('2d');c.font='40px {families}';c.fillStyle='#000';c.{how};c.fillRect(0,0,10,10)}}</script>",
            how = how.replace("TEXT", &format!("'{text}'"))
        )
    };
    let with_own = |body: &str| {
        let mut page = page(&opens(body));
        page.set_resource("/assets/own.ttf".into(), own.clone()).unwrap();
        page
    };
    let opened = |body: &str| {
        let mut page = with_own(body);
        click(&mut page);
        page
    };
    let (fill, measure) = ("fillText(TEXT,0,44)", "measureText(TEXT)");
    for (families, text, how, starts_again) in [
        ("Own", "Text", fill, false),
        ("Own", "Text", measure, false),
        ("Own, Inter", "Text", fill, false),
        ("Lora, Own", "Text", fill, false),
        // The kit's font goes first, or draws what the page's has not.
        ("Inter, Own", "Text", fill, true),
        ("sans-serif, Own", "Text", fill, true),
        ("Own", "Text\u{e9}", fill, true),
    ] {
        package::fonts_from_package();
        let body = drawing(families, text, how);
        let open = opened(&body);
        pixels(&open);
        inter_comes();
        let after = pixels(&open);
        assert!((after == pixels(&with_own(&body))) == starts_again, "{body}");
        assert!((after == pixels(&opened(&body))) != starts_again, "{body}");
    }
}

#[test]
fn a_font_the_page_brings_later_takes_the_place_of_every_other_of_its_name() {
    let _alone = no_font_came();
    inter_comes();
    let own = TestFont::new("Anything").advance(1000).build();
    let text = "<div style=\"line-height:60px\"><p style=\"font-family:Inter\">Report</p><p style=\"font-family:Inter;font-weight:700\">Report</p><p style=\"font-family:sans-serif\">Report</p></div>";
    let rule = "@font-face{font-family:Inter;src:url(/assets/own.ttf)}";
    let with = |body: &str| {
        let mut page = page(&(body.to_owned() + text));
        page.set_resource("/assets/own.ttf".into(), own.clone()).unwrap();
        page
    };
    let kits = pixels(&with(""));
    let from_the_start = pixels(&with(&format!("<style>{rule}</style>")));
    let later = format!(
        "<script>setTimeout(()=>{{const own=document.createElement('style');own.textContent='{rule}';document.head.appendChild(own)}},100)</script>"
    );
    let mut page = with(&later);
    assert!(pixels(&page) == kits, "until then its text is set in the kit's");
    page.execute("preview.advance", json!({ "duration": 200 })).unwrap();
    let after = pixels(&page);
    assert!(after != kits && after == from_the_start, "whenever it came, in every weight");
    let third_line = (120 * W * 4) as usize..(180 * W * 4) as usize;
    assert!(after[third_line.clone()] == kits[third_line], "the generic families stay the kit's");

    // Whichever came first: the kit's does not take the place of the page's.
    package::fonts_from_package();
    let mut page = with(&later);
    page.execute("preview.advance", json!({ "duration": 200 })).unwrap();
    click(&mut page);
    let without = pixels(&page);
    inter_comes();
    let after = pixels(&page);
    assert!(after != without && after == from_the_start);
}

/// Regression (issue-damaged-page-font): text in `Inter, Other` went to the next font it names when a
/// file that is no font was to take the place of Inter.
#[test]
fn a_font_that_cannot_be_read_leaves_the_others_of_its_name() {
    let _alone = no_font_came();
    inter_comes();
    let own = TestFont::new("Anything").advance(1000).build();
    let rule = |family: &str, file: &str| format!("@font-face{{font-family:{family};src:url(/assets/{file}.ttf)}}");
    let later = format!(
        "<script>setTimeout(()=>{{const own=document.createElement('style');own.textContent='{}';document.head.appendChild(own)}},100)</script>",
        rule("Inter", "cut")
    );
    let with = |families: &str, cut: &[u8]| {
        let mut page = page(&format!("{later}<style>{}</style><p style=\"font-family:{families}\">Report</p>", rule("Other", "own")));
        page.set_resource("/assets/own.ttf".into(), own.clone()).unwrap();
        page.set_resource("/assets/cut.ttf".into(), cut.to_vec()).unwrap();
        page
    };
    let signature_alone = [&[0, 1, 0, 0][..], &[0xff; 60]].concat();
    for cut in [&signature_alone[..], &own[..own.len() / 2], &own[..own.len() - 40]] {
        let mut page = with("Inter,Other", cut);
        let kits = pixels(&page);
        assert!(kits != pixels(&with("Other", cut)), "the two fonts draw the text differently");
        page.execute("preview.advance", json!({ "duration": 200 })).unwrap();
        assert!(pixels(&page) == kits, "{} bytes of a font: the text stays in the kit's", cut.len());
    }
    // The whole file does take its place.
    let mut page = with("Inter,Other", &own);
    let kits = pixels(&page);
    page.execute("preview.advance", json!({ "duration": 200 })).unwrap();
    assert!(pixels(&page) != kits);
}

#[test]
fn the_longest_movie_is_that_of_the_page_as_the_movie_lays_it_out() {
    let _alone = no_font_came();
    inter_comes();
    // Three hundred characters of a font to come are boxes, four in a line; in it they are three.
    let many = format!(
        "<!doctype html><style>body{{margin:0}}p{{margin:0;width:50px;font:16px/16px Inter}}</style><p>{}</p><div></div><script>document.querySelector('p').addEventListener('click',()=>{{document.querySelector('div').style.height='800px'}})</script>",
        "中".repeat(300)
    );
    let mut long = HtmlDocument::open("long.html", many.as_bytes()).unwrap();
    assert_eq!((long.height(), long.movie_pictures()), (1200, Ok(781)));
    click(&mut long);
    assert_eq!((long.height(), long.movie_pictures()), (2000, Ok(781)), "a click makes the preview longer, not the movie");
    chinese_comes();
    assert_eq!((long.height(), long.movie_pictures()), (2400, Ok(585)), "the font makes both longer");

    // A file handed over for the movie alone.
    let source = "<!doctype html><style>body{margin:0}img{display:block}</style><img src=tall.svg>";
    let mut page = HtmlDocument::open("tall.html", source.as_bytes()).unwrap();
    assert_eq!((page.height(), page.movie_pictures()), (480, Ok(1953)));
    let tall = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"640\" height=\"2000\"><rect width=\"640\" height=\"2000\"/></svg>";
    page.set_movie_file("/cases/tall.svg".into(), tall.into()).unwrap();
    assert_eq!((page.height(), page.movie_pictures()), (480, Ok(468)));
    let refused = page.export("mp4", &json!({ "duration": 19_501, "fps": 24 })).unwrap_err();
    assert!(refused.contains("at most 19500 ms at 24 fps"), "{refused}");
    page.forget_movie_files();
    assert_eq!(page.movie_pictures(), Ok(1953));
}
