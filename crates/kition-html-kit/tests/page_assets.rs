//! Bytes the host keeps (`KitModel` M30, the asset standard): a page names a picture, a font or
//! another file the host keeps as `kition-asset:<sha256>` in `src`, `href` and CSS `url()`. The
//! preview asks for the assets it does not hold (`missingAssets`), the editor reads them from the
//! host's asset store (`asset.get`) and hands them over (`setAsset`), and the page draws them. An
//! asset the host does not hold is reported missing like any file; a malformed reference names no
//! asset and is never resolved; a relative path to a file beside the page works as before.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::path::Path;

use base64::Engine as _;
use kition_html_kit::{HtmlDocument, PAGE_FOLDER};
use kition_kit::KitDocument;
use kition_kit::kdm::asset::{asset_ref, sha256_hex};

const W: u32 = 160;
const H: u32 = 40;
const GREEN: [u8; 3] = [23, 211, 97];

/// A 4×4 PNG in one colour, drawn by the engine itself.
fn green_png() -> Vec<u8> {
    let page = "<!doctype html><style>html,body{margin:0;background:#17d361}</style>";
    let options = kition_html_engine::RenderOptions { width: 4, height: 4, ..Default::default() };
    kition_html_engine::render(page, kition_html_engine::Resources::new(), &options).unwrap().png().unwrap()
}

fn pixel(rgba: &[u8], x: u32, y: u32) -> [u8; 3] {
    let at = ((y * W + x) * 4) as usize;
    [rgba[at], rgba[at + 1], rgba[at + 2]]
}

fn unavailable(doc: &HtmlDocument) -> Vec<String> {
    doc.check().into_iter().filter(|item| item.code == "html.resource-unavailable").map(|item| item.message).collect()
}

/// A page with the picture as an `<img>`, as a CSS background `url()`, and a picture beside the
/// page by its relative path.
fn page(reference: &str) -> String {
    format!(
        "<!doctype html><style>body{{margin:0;display:flex}}img,div{{width:40px;height:40px;display:block}}\
         div{{background:url({reference}) 0 0/40px 40px}}</style><img src=\"{reference}\"><div></div><img src=\"pics/dot.png\">"
    )
}

#[test]
fn a_page_draws_the_assets_it_names_once_the_preview_holds_their_bytes() {
    let bytes = green_png();
    let reference = asset_ref(&sha256_hex(&bytes));
    let mut doc = HtmlDocument::open("page.html", page(&reference).as_bytes()).unwrap();
    doc.set_viewport(W, H, false).unwrap();
    doc.set_resource(format!("{PAGE_FOLDER}pics/dot.png"), bytes.clone()).unwrap();

    assert_eq!(doc.missing_assets(), vec![reference.clone()], "the asset is asked for once");
    assert!(doc.missing_resources().is_empty(), "an asset is no file of the page's folder");
    let before = doc.render(0.0, 0.0, 1.0, W, H).unwrap();
    assert_ne!(pixel(&before, 20, 20), GREEN, "nothing is drawn before the bytes are handed over");
    assert_ne!(pixel(&before, 60, 20), GREEN);
    assert_eq!(pixel(&before, 100, 20), GREEN, "a picture beside the page resolves by its relative path");
    let reported = unavailable(&doc);
    assert!(reported.iter().any(|message| message.contains(&format!("`{reference}`"))), "the missing asset is reported: {reported:?}");

    assert!(doc.set_asset(&reference, bytes.clone()).unwrap(), "the preview did not hold the bytes");
    let after = doc.render(0.0, 0.0, 1.0, W, H).unwrap();
    assert_eq!(pixel(&after, 20, 20), GREEN, "the <img> draws the asset");
    assert_eq!(pixel(&after, 60, 20), GREEN, "the CSS url() draws the asset");
    assert_eq!(pixel(&after, 100, 20), GREEN, "the picture beside the page still draws");
    assert!(doc.missing_assets().is_empty());
    assert!(unavailable(&doc).is_empty(), "{:?}", unavailable(&doc));
    assert!(!doc.set_asset(&reference, bytes).unwrap(), "the preview holds the bytes already");
    assert_eq!(doc.save(None).unwrap(), page(&reference).as_bytes(), "the page is not changed: the bytes are never saved");
    assert!(!doc.dirty());
}

#[test]
fn a_font_face_source_resolves_through_the_asset_store() {
    common::give_inter();
    let lora = std::fs::read(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../conformance/assets/Lora-Variable.ttf"))).unwrap();
    let reference = asset_ref(&sha256_hex(&lora));
    let html = |source: &str| {
        format!(
            "<!doctype html><style>@font-face{{font-family:'Page Face';src:url({source})}}\
             body{{margin:0;background:#fff}}p{{margin:4px;font:28px 'Page Face'}}</style><p>Hamburg</p>"
        )
    };
    let draw = |source: &str, bytes: Option<&[u8]>| {
        let mut doc = HtmlDocument::open("font.html", html(source).as_bytes()).unwrap();
        doc.set_viewport(W, H, false).unwrap();
        if let Some(bytes) = bytes {
            doc.set_asset(&reference, bytes.to_vec()).unwrap();
        }
        let image = doc.render(0.0, 0.0, 1.0, W, H).unwrap();
        (image, doc.missing_assets(), unavailable(&doc))
    };
    let (without, missing, reported) = draw(&reference, None);
    assert_eq!(missing, vec![reference.clone()]);
    assert!(reported.iter().any(|message| message.contains(&reference)), "{reported:?}");
    let (with, missing, reported) = draw(&reference, Some(lora.as_slice()));
    assert!(missing.is_empty() && reported.is_empty(), "{missing:?} {reported:?}");
    assert!(with != without, "the font the asset holds draws the text");
    let inline = format!("data:font/ttf;base64,{}", base64::engine::general_purpose::STANDARD.encode(&lora));
    assert!(draw(&inline, None).0 == with, "the asset draws as the same font written into the page");
}

#[test]
fn a_malformed_reference_is_never_resolved() {
    let bytes = green_png();
    let hash = sha256_hex(&bytes);
    let malformed = [
        format!("kition-asset:{}", hash.to_uppercase()),
        format!("kition-asset:{}", &hash[1..]),
        format!("kition-asset:{hash}0"),
        format!("kition-asset:{hash}?v=2"),
        format!("kition-asset:{hash}#top"),
        format!("kition-asset:/{hash}"),
        format!("kition-asset://kit.invalid/{hash}"),
        format!("kition-asset:sha256-{hash}"),
    ];
    for reference in malformed {
        let mut doc = HtmlDocument::open("page.html", page(&reference).as_bytes()).unwrap();
        doc.set_viewport(W, H, false).unwrap();
        // The preview holds the asset's bytes: a malformed reference still does not reach them.
        doc.set_asset(&asset_ref(&hash), bytes.clone()).unwrap();
        let image = doc.render(0.0, 0.0, 1.0, W, H).unwrap();
        assert_ne!(pixel(&image, 20, 20), GREEN, "{reference} is not drawn");
        assert_ne!(pixel(&image, 60, 20), GREEN, "{reference} is not drawn as a background");
        assert!(doc.missing_assets().is_empty(), "{reference} names no asset to ask the host for");
        let reported = unavailable(&doc);
        assert!(reported.iter().any(|message| message.contains("`kition-asset:")), "{reference} is reported missing: {reported:?}");
    }
}

#[test]
fn the_preview_takes_only_an_assets_own_bytes() {
    let bytes = green_png();
    let reference = asset_ref(&sha256_hex(&bytes));
    let mut doc = HtmlDocument::open("page.html", page(&reference).as_bytes()).unwrap();
    for wrong in [reference.to_uppercase(), reference[..reference.len() - 1].to_owned(), "pics/dot.png".into(), "/assets/dot.png".into()] {
        assert!(doc.set_asset(&wrong, bytes.clone()).is_err_and(|error| error.starts_with("invalid-params")), "{wrong} is no asset reference");
    }
    let other = b"not the picture".to_vec();
    assert!(doc.set_asset(&reference, other).is_err_and(|error| error.starts_with("invalid-params")), "bytes of another hash are refused");
    assert_eq!(doc.missing_assets(), vec![reference.clone()], "a refused hand-over leaves the asset missing");
    assert!(doc.set_resource(reference.clone(), bytes).is_err(), "an asset is not a file under /assets/ or the page's folder");
}
