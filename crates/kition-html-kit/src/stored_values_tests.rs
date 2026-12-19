//! What a page stores is what its schema describes (KitModel M31): the schema describes every
//! value, every type it names resolves, and the content of a page using every stored feature, of
//! every committed HTML file and of the minimal file `docs/format.md` shows conforms to it
//! (`kition_kdm::testing::conformance`), the shared `kdm.CommentAnchor` as kition-sdk publishes it.
use super::*;
use kition_kit::kdm::KdmState;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Asserts that `kdm_state`'s content conforms to the schema with a clean report: nothing
/// undescribed, nothing unresolved, no violation.
fn assert_conforms(what: &str, kdm_state: &KdmState) {
    let report = kition_kit::kdm::testing::conformance(kdm_state).unwrap_or_else(|error| panic!("{what}: conformance: {error}"));
    assert!(report.is_clean(), "{what}:\n{report}");
}

fn content(kdm_state: &KdmState) -> Value {
    let bytes = kdm_state.content_snapshot().unwrap_or_else(|error| panic!("content: {error}"));
    serde_json::from_slice(&bytes).unwrap_or_else(|error| panic!("content: {error}"))
}

/// A page using every value the kit stores: a source with a byte order mark, CRLF line ends,
/// non-ASCII text and asset references (in `src`, CSS `url()` and `@font-face`), changed by an
/// edit; and comment threads, one with a label, a reply, an edited comment, resolved and moved,
/// one written by an agent without a label or a display name.
fn every_stored_value() -> Result<HtmlDocument, String> {
    let asset = format!("kition-asset:{}", "ab".repeat(32));
    let page = format!(
        "\u{feff}<!doctype html>\r\n<html lang=\"en\"><head><style>@font-face{{font-family:Brand;src:url({asset})}}body{{background:url({asset})}}</style></head>\r\n<body><h1>Caf\u{e9}</h1><img src=\"{asset}\" alt=\"Poster\"></body></html>\r\n"
    );
    let mut doc = HtmlDocument::open("page.html", page.as_bytes())?;
    doc.execute("file.setSource", json!({ "source": page.replace("Caf\u{e9}", "Caf\u{e9} cr\u{e8}me") }))?;
    let added = doc.execute(
        "comment.add",
        json!({ "anchor": { "page": "page", "point": { "x": 40.5, "y": 24 }, "label": "Heading" }, "body": "Bigger?", "author": "person:ada", "name": "Ada", "created": "2026-12-06T10:00:00Z" }),
    )?;
    let reply = doc.execute("comment.reply", json!({ "id": added["id"], "body": "Yes", "name": "Ada" }))?;
    doc.execute("comment.edit", json!({ "id": reply["id"], "body": "Yes, 32 px" }))?;
    doc.execute("comment.resolve", json!({ "id": added["id"] }))?;
    doc.execute("comment.move", json!({ "id": added["id"], "anchor": { "page": "page", "point": { "x": 12, "y": 300.25 }, "label": "Poster" } }))?;
    doc.execute_as(
        "comment.add",
        json!({ "anchor": { "page": "page", "point": { "x": 0, "y": 0 } }, "body": "From the agent" }),
        &Origin::agent("agent:helper"),
    )?;
    Ok(doc)
}

#[test]
fn a_page_using_every_stored_value_conforms_to_the_schema() -> Result<(), String> {
    let doc = every_stored_value()?;
    let kdm_state = doc.session().kdm_state();
    assert_conforms("a page using every stored value", kdm_state);
    let stored = content(kdm_state);
    let objects: Vec<&Value> = stored["objects"].as_object().into_iter().flatten().map(|(_, object)| object).collect();
    let anchors: Vec<&Value> = objects.iter().filter(|object| object["$type"] == "CommentThread").map(|object| &object["anchor"]).collect();
    assert_eq!(anchors.len(), 2, "two threads: {anchors:?}");
    for key in ["page", "point", "label"] {
        assert!(anchors.iter().any(|anchor| anchor.get(key).is_some()), "an anchor with `{key}`: {anchors:?}");
    }
    assert!(objects.iter().any(|object| object["$type"] == "CommentThread" && object["resolved"] == true), "a resolved thread: {objects:?}");
    assert_eq!(objects.iter().filter(|object| object["$type"] == "Comment").count(), 3, "{objects:?}");

    // The KDM state the host stores beside the file, reopened with the file.
    let snapshot = doc.session().snapshot().map_err(|error| error.to_string())?;
    let saved = doc.save(None)?;
    let reopened = HtmlDocument::open_with_kdm_state("page.html", &saved, &snapshot, &[])?;
    assert_conforms("the stored KDM state reopened", reopened.session().kdm_state());
    Ok(())
}

/// A thread on a range of the source and one on a point quoting its element conform to the
/// schema, as do they once the range's text is all gone (an empty range).
#[test]
fn threads_on_the_source_and_on_an_element_conform_to_the_schema() -> Result<(), String> {
    let mut doc = HtmlDocument::open("page.html", b"<p>Doors open</p>")?;
    doc.execute(
        "comment.add",
        json!({ "anchor": { "ids": ["page"], "field": "source", "range": { "start": 3, "end": 8 }, "label": "Line 1" }, "body": "Earlier?" }),
    )?;
    doc.execute(
        "comment.add",
        json!({ "anchor": { "page": "page", "point": { "x": 1, "y": 2 }, "quote": "Doors open", "label": "<p>" }, "body": "Bigger?" }),
    )?;
    assert_conforms("threads on the source and on an element", doc.session().kdm_state());
    doc.execute("file.setSource", json!({ "source": "<p> open</p>" }))?;
    assert_conforms("a thread whose text is gone", doc.session().kdm_state());
    Ok(())
}

/// Every committed HTML file of the kit (the conformance fixtures, the agent cases' inputs and
/// the editor's sample), opened as a page, conforms to the schema.
#[test]
fn every_committed_page_conforms_to_the_schema() -> Result<(), String> {
    let root = repo();
    let mut files = Vec::new();
    let mut folders = vec![root.join("conformance"), root.join("cases"), root.join("web/sample")];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).map_err(|error| format!("{}: {error}", folder.display()))? {
            let path = entry.map_err(|error| error.to_string())?.path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|extension| extension == "html" || extension == "htm") {
                files.push(path);
            }
        }
    }
    assert!(files.len() >= 10, "the committed pages: {files:?}");
    for file in files {
        let bytes = std::fs::read(&file).map_err(|error| format!("{}: {error}", file.display()))?;
        let name = file.file_name().and_then(|name| name.to_str()).unwrap_or("page.html");
        let session = KitSession::<HtmlModel>::import(name, &bytes, Box::new(MemoryBlobs::default()), ActorId::random())
            .map_err(|error| format!("{}: {error}", file.display()))?;
        assert_conforms(&file.display().to_string(), session.kdm_state());
    }
    Ok(())
}

/// The JSON block of `docs/format.md`'s "A minimal file" section.
fn minimal_file_on_the_format_page() -> Value {
    let path = repo().join("docs/format.md");
    let page = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let section = page.split_once("## A minimal file").map_or("", |(_, rest)| rest);
    let block = section.split_once("```json\n").and_then(|(_, rest)| rest.split_once("\n```")).map(|(block, _)| block);
    let block = block.unwrap_or_else(|| panic!("docs/format.md: no ```json block under \"A minimal file\""));
    serde_json::from_str(block).unwrap_or_else(|error| panic!("docs/format.md: the minimal file is not JSON: {error}"))
}

/// The ids of `content`'s objects by type, for the types that have exactly one object.
fn ids_by_type(content: &Value) -> BTreeMap<String, Option<String>> {
    let mut out = BTreeMap::new();
    for (id, object) in content.get("objects").and_then(Value::as_object).into_iter().flatten() {
        let ty = object.get("$type").and_then(Value::as_str).unwrap_or_default().to_owned();
        out.entry(ty).and_modify(|seen| *seen = None).or_insert_with(|| Some(id.clone()));
    }
    out
}

/// The minimal file `docs/format.md` shows is literally the content of a new page with one comment
/// thread, as the kit stores it, the ids it mints for every page aside (the document's, the
/// thread's and the comment's), and it conforms to the schema.
#[test]
fn the_minimal_file_on_the_format_page_is_what_the_kit_stores() -> Result<(), String> {
    let mut doc = HtmlDocument::create("Untitled HTML.html", 640, 480)?;
    doc.execute(
        "comment.add",
        json!({ "anchor": { "page": "page", "point": { "x": 40, "y": 24 }, "label": "Heading" }, "body": "Bigger?", "author": "person:ada", "name": "Ada", "created": "2026-12-06T10:00:00Z" }),
    )?;
    let kdm_state = doc.session().kdm_state();
    let stored = content(kdm_state);
    let page = minimal_file_on_the_format_page();
    let mut text = stored.to_string();
    let theirs = ids_by_type(&page);
    for (ty, ours) in ids_by_type(&stored) {
        if let (Some(ours), Some(Some(theirs))) = (ours, theirs.get(&ty))
            && ours != *theirs
        {
            text = text.replace(&ours, theirs);
        }
    }
    if let (Some(ours), Some(theirs)) = (stored["docId"].as_str(), page["docId"].as_str()) {
        text = text.replace(ours, theirs);
    }
    let stored: Value = serde_json::from_str(&text).map_err(|error| error.to_string())?;
    let pretty = serde_json::to_string_pretty(&stored).unwrap_or_default();
    assert!(stored == page, "docs/format.md's minimal file is not what the kit stores; the kit stores:\n{pretty}");
    assert_conforms("the minimal file", kdm_state);
    Ok(())
}
