//! `template.instantiate` (`KitTemplates 1.0`, the kits' engine row of section 12) on the HTML kit,
//! as a host calls it: kition-headless's conformance check (`template_ready`) with sample pages. A
//! page is its HTML source and has no place for Kition data (document data D2), so a new page made
//! from a template is the template's bytes, with no Kition id; a template that shows an attachment
//! (`kition-asset:<sha256>`) comes as a package of its objects and the new page keeps them (TA1 to
//! TA4); a file of another format and a package of another kit's document are refused, and an
//! existing target is never replaced (TI6). The editor's own steps (the engine's `forkFile` and
//! `instantiateFormat`) leave every sample's bytes as they are (`check_with_page`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_headless::template_ready::{self, Object, Page, Template};
use kition_headless::{FileIdentity, Headless, KitInfo};
use kition_html_kit::HtmlDocument;
use kition_kit::kdm::asset::sha256_hex;

const MANIFEST: &str = include_str!("../../../kit.json");

/// A 1x1 PNG: the logo a letterhead template shows.
const LOGO: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
    0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xf0,
    0x1f, 0x00, 0x05, 0x00, 0x01, 0xff, 0x89, 0x99, 0x3d, 0x1d, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

/// A landing page with a style sheet and CRLF line ends, kept byte for byte.
const LANDING: &str = "<!doctype html>\r\n<html lang=\"en\">\r\n<head><meta charset=\"utf-8\"><title>Launch</title>\r\n\
<style>body{font-family:sans-serif;margin:2rem}h1{color:#1f6feb}</style></head>\r\n\
<body><h1>Launch</h1><p>One sentence on what it does.</p></body>\r\n</html>\r\n";

/// A letterhead that shows the logo, an attachment the workspace keeps.
fn letterhead(hash: &str) -> String {
    format!("<!doctype html><html><body><img src=\"kition-asset:{hash}\" alt=\"Logo\" width=\"64\"><p>Dear reader,</p></body></html>\n")
}

#[test]
fn pages_instantiate_as_templates_by_the_rules() {
    let hash = sha256_hex(LOGO);
    let logo = Object { bytes: LOGO.to_vec(), mime: "image/png".into() };
    let templates = [
        Template::new("landing.html", LANDING),
        Template::new("notice.htm", "<p>Closed on <b>Monday</b>.</p>\n"),
        Template::new("letterhead.html", letterhead(&hash)).objects([(hash.clone(), logo)]),
    ];
    let kit = || {
        let info = KitInfo::from_manifest(MANIFEST, &[], kition_html_kit::EDITOR_STATE).unwrap();
        Headless::<HtmlDocument>::with_kdm_state_port(info).with_file_identity(FileIdentity::NotEmbedded).with_document_data()
    };
    if let Err(failures) = template_ready::check_with_page(MANIFEST, &templates, &(), Page::of::<HtmlDocument>(), kit) {
        panic!("template.instantiate breaks the rules:\n{}", failures.join("\n"));
    }
}
