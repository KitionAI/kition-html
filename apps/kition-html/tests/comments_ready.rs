//! The seven comment commands as an agent runs them, in every kit alike (KitCommon CM-C2a), through
//! kition-sdk's shared contract (`kition_headless::comments_ready`) against the backend
//! `kition-html` serves (case `html.review.comments/agent`).
#![allow(clippy::unwrap_used, clippy::panic)]

use std::path::Path;

use kition_headless::comments_ready::{self, CommentPlace, CommentPlaces, Comments, Orphan, Selection};
use kition_headless::{FileIdentity, Headless, KitInfo};
use kition_html_kit::HtmlDocument;
use kition_kit::session::KitSessionDocument;
use serde_json::json;

const MANIFEST: &str = include_str!("../../../kit.json");

fn kit() -> Headless<HtmlDocument> {
    let info = KitInfo::from_manifest(MANIFEST, &[], &["width", "height"]).unwrap();
    Headless::with_kdm_state_port(info).with_file_identity(FileIdentity::NotEmbedded).with_document_data()
}

fn places() -> CommentPlaces {
    CommentPlaces {
        anchor: CommentPlace::new(json!({ "page": "page", "point": { "x": 40, "y": 48.5 }, "label": "Title" })),
        elsewhere: CommentPlace::new(json!({ "page": "page", "point": { "x": 60, "y": 130 } })),
        orphan: Orphan::Never {
            why: "a point is on the one page of the file, whatever the page shows there",
            after: vec![("file.setSource".to_owned(), json!({ "source": "" }))],
        },
    }
}

#[test]
fn an_agents_comments_are_as_in_every_kit() {
    let repo = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    kition_headless::give_resources::<HtmlDocument>(repo).unwrap();
    let comments = Comments {
        file: "basic.html",
        places: |_| Ok(places()),
        select: Selection::Never("the text selected in the source is the page's field's: the engine is not told of it"),
        role: |doc: &mut HtmlDocument, role| doc.session_mut().set_comment_role(role),
        undoes: true,
    };
    if let Err(failures) = comments_ready::check(MANIFEST, repo, kit, comments) {
        panic!("{failures:#?}");
    }
}
