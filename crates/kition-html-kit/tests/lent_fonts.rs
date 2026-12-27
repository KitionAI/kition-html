//! Regression (`regressions/issue-computer-fonts`): a page's text is set in the fonts installed where
//! the host runs. The kit names the families of the text a page shows, takes the files the host lends
//! (engine contract E9b) and draws with them; the page's own fonts go before them. A test binary of
//! its own, in one test: lent fonts are the process's.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use kition_fontbook::testing::{TestFont, collection};
use kition_html_kit::{HtmlDocument, add_font};
use kition_kit::KitDocument;
use kition_kit::fonts::{FontFamilyEntry, FontFile, FontUse};
use serde_json::json;

const W: u32 = 400;
const H: u32 = 300;

fn page(body: &str) -> HtmlDocument {
    let source = format!("<!doctype html><style>body{{margin:0;background:#fff;font-size:40px}}p{{margin:0}}</style>{body}");
    let mut page = HtmlDocument::open("lent.html", source.as_bytes()).unwrap();
    page.set_viewport(W, H, false).unwrap();
    page
}

fn pixels(page: &HtmlDocument) -> Vec<u8> {
    page.render(0.0, 0.0, 1.0, W, H).unwrap()
}

/// How a page of `body` looks, opened now.
fn drawn_now(body: &str) -> Vec<u8> {
    pixels(&page(body))
}

/// How far from the left the picture's ink reaches.
fn reach(rgba: &[u8]) -> usize {
    rgba.as_chunks::<4>().0.iter().enumerate().filter(|(_, pixel)| pixel[0] < 128).map(|(at, _)| at % W as usize + 1).max().unwrap_or(0)
}

fn font(font_family: &str, weight: u16, italic: bool) -> FontUse {
    FontUse { font_family: font_family.into(), weight: Some(weight), italic: Some(italic) }
}

/// The families a page asks for, as they come.
fn asks(page: &HtmlDocument) -> Vec<String> {
    page.font_families().into_iter().map(|font| font.font_family).collect()
}

fn lend(fonts: &[TestFont]) -> usize {
    HtmlDocument::add_fonts(fonts.iter().map(|font| FontFile { bytes: font.build(), indices: Vec::new() }).collect())
}

fn text_in(families: &str, text: &str) -> String {
    format!("<p style=\"font-family:{families}\">{text}</p>")
}

fn svg_in(family: &str, text: &str) -> String {
    format!(
        "<svg width=\"400\" height=\"60\" viewBox=\"0 0 400 60\" style=\"display:block\"><text x=\"0\" y=\"44\" font-size=\"40\" font-family=\"{family}\">{text}</text></svg>"
    )
}

fn canvas_in(family: &str, text: &str) -> String {
    format!(
        "<canvas width=400 height=60 style=\"display:block\"></canvas><script>{{const c=document.querySelector('canvas').getContext('2d');c.font='40px \"{family}\"';c.fillText('{text}',0,44)}}</script>"
    )
}

/// Text written every way a page has.
fn every_way(family: &str) -> [String; 5] {
    [
        text_in(&format!("'{family}'"), "Report"),
        format!("<style>:root{{--head:'{family}'}}h1{{margin:0;font:italic 700 40px var(--head),sans-serif}}</style><h1>Report</h1>"),
        format!("<style>p::before{{content:'Report';font-family:'{family}'}}</style><p></p>"),
        svg_in(family, "Report"),
        canvas_in(family, "Report"),
    ]
}

#[test]
fn a_page_is_drawn_in_the_fonts_the_host_lends() {
    common::give_inter();
    let song = |family: &str| text_in(&format!("'{family}'"), "中文标题");
    let open = page(&every_way("Test Sans").concat());
    assert!(open.font_families().is_empty(), "nothing is asked for before the host said what it has");

    let entry = |name: &str, local_names: &[&str]| FontFamilyEntry {
        font_family: name.into(),
        local_names: local_names.iter().map(|name| (*name).to_owned()).collect(),
    };
    let names = [
        "Test Sans",
        "Test Hidden",
        "Test Brand",
        "Test Gone",
        "Test First",
        "Test Second",
        "Test Third",
        "Test Late",
        "Test Svg",
        "Test Canvas",
        "Test Latin",
        "Test Han",
        "Test Later",
        "Test Last",
        "Inter",
    ];
    let mut listed: Vec<_> = names.into_iter().map(|name| entry(name, &[])).collect();
    listed.push(entry("Test Song", &["测试宋体"]));
    HtmlDocument::set_font_families(&listed);

    // What the page shows, each with its weight and slant, by either name; no family the host has not
    // got, and none of text that is not shown.
    let regular = [font("Test Sans", 400, false)];
    for (way, body) in every_way("Test Sans").iter().enumerate() {
        let expected = if way == 1 { [font("Test Sans", 700, true)] } else { regular.clone() };
        assert_eq!(page(body).font_families(), expected, "{body}");
    }
    assert_eq!(page(&song("测试宋体")).font_families(), [font("测试宋体", 400, false)]);
    let hidden = text_in("'No Such Family',sans-serif", "Report") + "<p style=\"display:none;font-family:'Test Hidden'\">Report</p>";
    assert!(page(&hidden).font_families().is_empty());

    // Lent, it draws the text of a page that was open, and of one opened now.
    let others =
        ["Report", "中文标题"].map(|text| text_in("'No Such Family'", text) + &svg_in("No Such Family", text) + &canvas_in("No Such Family", text));
    let looked = others.each_ref().map(|body| drawn_now(body));
    let before = pixels(&open);
    let hei_and_song =
        collection(&[TestFont::new("Test Hei").chars("中文标题"), TestFont::new("Test Song").named("测试宋体").chars("中文标题").advance(900)]);
    let sans = TestFont::new("Test Sans").build();
    let files = vec![FontFile { bytes: hei_and_song.clone(), indices: vec![1] }, FontFile { bytes: sans, indices: vec![] }];
    assert_eq!(HtmlDocument::add_fonts(files), 2);
    assert_eq!(HtmlDocument::add_fonts(vec![FontFile { bytes: hei_and_song, indices: vec![1] }]), 0, "lent again");
    let after = pixels(&open);
    assert!(after != before && after == drawn_now(&every_way("Test Sans").concat()), "as if the font had been there");
    for (named, unnamed) in every_way("Test Sans").iter().zip(every_way("No Such Family")) {
        assert!(drawn_now(named) != drawn_now(&unnamed), "{named}");
    }
    // One face of the collection, the one lent, by either name.
    assert!(drawn_now(&song("Test Song")) == drawn_now(&song("测试宋体")));
    let reaches = reach(&drawn_now(&song("Test Song")));
    assert!((130..=150).contains(&reaches), "four characters as wide as that face has them: {reaches}");
    assert!(drawn_now(&song("Test Hei")) == drawn_now(&song("No Such Family")), "a face that was not lent draws nothing");
    // It draws no text that does not name it, not even characters nothing else has.
    for (body, looked) in others.iter().zip(&looked) {
        assert!(drawn_now(body) == *looked, "{body}");
    }

    // The page's own font of a name goes before the computer's, which is not asked for.
    let own = TestFont::new("Own Face").advance(1000).build();
    let rule = "<style>@font-face{font-family:'Test Brand';src:url(/assets/own.ttf)}</style>";
    let brings = |bytes: &[u8], body: &str| {
        let mut page = page(body);
        page.set_resource("/assets/own.ttf".into(), bytes.to_vec()).unwrap();
        page
    };
    let brand = text_in("'Test Brand'", "Report");
    let pages = [
        brings(&own, &(rule.to_owned() + &brand)),
        brings(&TestFont::new("Test Brand").advance(1000).build(), &(brand.clone() + &svg_in("Test Brand", "Report"))),
    ];
    let own_font = pages.each_ref().map(pixels);
    assert!(pages.iter().all(|page| page.font_families().is_empty()), "{:?}", pages.each_ref().map(asks));
    assert_eq!(asks(&page(&brand)), ["Test Brand"]);
    assert_eq!(lend(&[TestFont::new("Test Brand")]), 1);
    assert!(pages.each_ref().map(pixels) == own_font && drawn_now(&brand) != own_font[0]);

    // One family after another, until every character has a font.
    let several = page(&text_in("'Test First','Test Second','Test Third'", "Report 标"));
    assert_eq!(asks(&several), ["Test First"]);
    assert_eq!(lend(&[TestFont::new("Test First")]), 1);
    assert_eq!(asks(&several), ["Test First", "Test Second"], "for the character the first lacks");
    assert_eq!(lend(&[TestFont::new("Test Second").chars("标")]), 1);
    assert_eq!(asks(&several), ["Test First", "Test Second"]);
    // A family the host does not lend after all holds nothing up.
    let gone = page(&text_in("'Test Gone','Test Second'", "Report"));
    assert_eq!(asks(&gone), ["Test Gone"]);
    assert_eq!(asks(&gone), ["Test Gone", "Test Second"]);

    // Text a click brings up is asked for then, and stays when its font comes.
    let shows = "<button style=\"position:absolute;left:0;top:0;width:100px;height:40px\"></button><p id=late style=\"padding-top:60px;font-family:'Test Late'\"></p><script>document.querySelector('button').addEventListener('click',()=>{document.querySelector('#late').textContent='Report'})</script>";
    let clicked = || {
        let mut page = page(shows);
        assert!(asks(&page).is_empty());
        assert_eq!(page.execute("preview.click", json!({ "x": 20, "y": 20 })).unwrap()["changed"], true);
        page
    };
    let late = clicked();
    let in_inter = pixels(&late);
    assert_eq!(asks(&late), ["Test Late"]);
    assert_eq!(lend(&[TestFont::new("Test Late")]), 1);
    let in_late = pixels(&late);
    assert!(in_late != in_inter && in_late != drawn_now(shows), "the text is there, in its font");
    assert!(in_late == pixels(&clicked()));

    // An SVG image and a canvas keep the font they were drawn with: a page that ran on starts again
    // when one of them has text to set in the font that came, and stays as it is for any other font.
    let click = |body: &str| {
        let mut page = page(&(shows.to_owned() + body));
        assert_eq!(page.execute("preview.click", json!({ "x": 20, "y": 20 })).unwrap()["changed"], true);
        page
    };
    let pictures: [fn(&str, &str) -> String; 2] = [svg_in, canvas_in];
    for (family, picture) in ["Test Svg", "Test Canvas"].into_iter().zip(pictures) {
        let body = picture(family, "Report");
        let ran = click(&body);
        assert!(asks(&ran).contains(&family.to_owned()));
        let before = pixels(&ran);
        assert_eq!(lend(&[TestFont::new(family)]), 1);
        let after = pixels(&ran);
        assert!(after != before && after == drawn_now(&(shows.to_owned() + &body)), "{family}: as if the font had been there");
        // The bold of the family draws none of the picture's text.
        let body = body + &format!("<b style=\"font-family:'{family}'\">Report</b>");
        let ran = click(&body);
        let before = pixels(&ran);
        assert_eq!(lend(&[TestFont::new(family).style("Bold", 700, false).advance(900)]), 1);
        let after = pixels(&ran);
        assert!(after != before && after == pixels(&click(&body)), "{family}: the text in bold, in its font");
        assert!(after != drawn_now(&(shows.to_owned() + &body)), "{family}: what the click brought up is there");
    }

    // A movie is made in the fonts of the text it shows later than the preview, which are asked for
    // with the export, all at once.
    let later = "<p id=later style=\"font-family:'Test Later','Test Last'\"></p><script>setTimeout(()=>{document.querySelector('#later').textContent='Report'},400)</script>";
    let film = page(later);
    let movie_fonts = |duration: u32| film.command_fonts("file.export", &json!({ "format": "mp4", "duration": duration, "fps": 2 }));
    assert!(film.font_families().is_empty() && movie_fonts(400).is_empty());
    assert!(film.command_fonts("file.inspect", &json!({})).is_empty());
    assert_eq!(movie_fonts(1000), [font("Test Last", 400, false), font("Test Later", 400, false)]);
    let movie = |page: &HtmlDocument| page.export("mp4", &json!({ "duration": 1000, "fps": 2 })).unwrap();
    let without = movie(&film);
    assert_eq!(lend(&[TestFont::new("Test Later").advance(900)]), 1);
    assert!(movie(&film) != without && movie(&film) == movie(&page(later)));

    // A lent font goes before the kit's own of the same name, which still serves the generic families.
    let ways = [text_in("Inter", "Report"), svg_in("Inter", "Report")];
    let generic = [text_in("sans-serif", "Report"), svg_in("sans-serif", "Report")];
    let (kits, serves) = (ways.each_ref().map(|body| drawn_now(body)), generic.each_ref().map(|body| drawn_now(body)));
    assert_eq!(asks(&page(&ways[0])), ["Inter"]);
    assert_eq!(lend(&[TestFont::new("Inter")]), 1);
    for ((body, kits), (generic, serves)) in ways.iter().zip(&kits).zip(generic.iter().zip(&serves)) {
        assert!(drawn_now(body) != *kits, "{body}");
        assert!(drawn_now(generic) == *serves, "{generic}");
    }

    // A character the first family lacks is drawn by the next one the text names, past a generic
    // family too, and not by the kit's fallback; the others stay in the first, though the next has them.
    assert_eq!(add_font(&TestFont::new("Kit Fallback").chars("标").advance(300).build()), 1);
    let mixed = [
        text_in("'Test Latin',sans-serif,'Test Han'", "Report标"),
        svg_in("Test Latin, sans-serif, Test Han", "Report标"),
        canvas_in("Test Latin\", sans-serif, \"Test Han", "Report标"),
    ];
    let open = page(&mixed.concat());
    assert_eq!(asks(&open), ["Test Latin"]);
    assert_eq!(lend(&[TestFont::new("Test Latin")]), 1);
    assert_eq!(asks(&open), ["Test Latin", "Test Han"]);
    assert_eq!(lend(&[TestFont::new("Test Han").chars("标").advance(900)]), 1);
    assert!(pixels(&open) == drawn_now(&mixed.concat()));
    for body in &mixed {
        // Six characters 24 pixels wide and one of 36, whose ink ends 2 before.
        let reaches = reach(&drawn_now(body));
        assert!((176..=180).contains(&reaches), "{body}: {reaches}");
    }
    let after_generic = [text_in("sans-serif,'Test Han'", "标"), svg_in("sans-serif, Test Han", "标")];
    for body in &after_generic {
        assert!((32..=36).contains(&reach(&drawn_now(body))), "{body}");
    }
    // Text that names no other family is drawn by the kit's fallback, as before.
    assert!((8..=12).contains(&reach(&drawn_now(&text_in("sans-serif", "标")))));
}
