//! The KHP Agent-ready phases (KHP `spec/conformance.md`) through kition-sdk's shared check
//! (`kition_headless::agent_ready`), against the backend `kition-html` serves over the Kit Protocol,
//! on the fixtures in `conformance/`.
#![allow(clippy::panic)]

use std::path::Path;

use kition_headless::{FileIdentity, Headless, KitInfo};
use kition_html_kit::HtmlDocument;

const MANIFEST: &str = include_str!("../../../kit.json");

fn kit() -> Headless<HtmlDocument> {
    let repo = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    kition_headless::give_resources::<HtmlDocument>(repo).unwrap_or_else(|error| panic!("the kit's fonts: {error}"));
    let info = KitInfo::from_manifest(MANIFEST, &[], &["width", "height"]).unwrap_or_else(|error| panic!("kit.json: {error:?}"));
    Headless::with_kdm_state_port(info).with_file_identity(FileIdentity::NotEmbedded)
}

#[test]
fn passes_the_shared_agent_ready_check() {
    let repo = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    if let Err(failures) = kition_headless::agent_ready::check(MANIFEST, repo, kit) {
        panic!("{failures:#?}");
    }
}
