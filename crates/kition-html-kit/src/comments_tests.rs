//! Comment threads on a page (`comments`): at a point of the page, beside the source, never in the
//! HTML file; each write is one undo step of its writer, and a comment is changed by its author only.
use super::*;
use kition_kit::session::KitSessionDocument;

const PAGE: &str = "<!doctype html><html><body><h1>Spring concert</h1></body></html>\n";

fn threads(doc: &mut HtmlDocument) -> Result<Vec<Value>, String> {
    Ok(doc.execute("comment.list", json!({}))?["threads"].as_array().cloned().unwrap_or_default())
}

#[test]
fn a_thread_sits_at_a_point_of_the_page_beside_the_source() -> Result<(), String> {
    let mut doc = HtmlDocument::open("page.html", PAGE.as_bytes())?;
    let added = doc.execute(
        "comment.add",
        json!({ "anchor": { "page": "page", "point": { "x": 40, "y": 24 }, "label": "Heading" }, "body": "Bigger?", "author": "person:ada", "name": "Ada", "created": "2026-12-03T10:00:00Z" }),
    )?;
    let thread = added["id"].as_str().ok_or("comment.add answers the thread")?.to_owned();
    let listed = threads(&mut doc)?;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["id"], thread.as_str());
    assert_eq!(listed[0]["page"], "page");
    assert_eq!(listed[0]["anchor"], json!({ "page": "page", "point": { "x": 40, "y": 24 }, "label": "Heading" }));
    assert_eq!(listed[0]["comments"][0]["body"], "Bigger?");
    assert_eq!(listed[0]["comments"][0]["author"], "person:ada");
    assert_eq!(listed[0]["comments"][0]["name"], "Ada");
    // The HTML file holds the page only; the thread is in the replica, and it makes the page dirty
    // so a save writes the replica.
    assert_eq!(doc.save(None)?, PAGE.as_bytes());
    assert!(doc.dirty(), "a new comment is a change to save");
    doc.mark_saved();
    assert!(!doc.dirty());
    // Reopened on its replica, the thread is there.
    let snapshot = doc.session().snapshot().map_err(|error| error.to_string())?;
    let mut reopened = HtmlDocument::open_with_replica("page.html", PAGE.as_bytes(), &snapshot, &[])?;
    assert_eq!(threads(&mut reopened)?.len(), 1);
    assert!(!reopened.dirty());
    Ok(())
}

#[test]
fn replies_resolve_move_and_delete_are_each_one_undo_step() -> Result<(), String> {
    let mut doc = HtmlDocument::open("page.html", PAGE.as_bytes())?;
    let thread = doc.execute("comment.add", json!({ "anchor": { "page": "page", "point": { "x": 10, "y": 10 } }, "body": "One" }))?["id"].clone();
    let reply = doc.execute("comment.reply", json!({ "id": thread, "body": "Two" }))?["id"].clone();
    assert_eq!(threads(&mut doc)?[0]["comments"].as_array().map(Vec::len), Some(2));
    doc.execute("comment.edit", json!({ "id": reply, "body": "Two, edited" }))?;
    assert_eq!(threads(&mut doc)?[0]["comments"][1]["body"], "Two, edited");
    doc.execute("comment.resolve", json!({ "id": thread }))?;
    assert_eq!(threads(&mut doc)?[0]["resolved"], true);
    doc.execute("comment.move", json!({ "id": thread, "anchor": { "page": "page", "point": { "x": 99, "y": 5 } } }))?;
    assert_eq!(threads(&mut doc)?[0]["anchor"]["point"], json!({ "x": 99, "y": 5 }));
    doc.execute("edit.undo", json!({}))?;
    assert_eq!(threads(&mut doc)?[0]["anchor"]["point"], json!({ "x": 10, "y": 10 }), "undo takes the move back");
    doc.execute("comment.delete", json!({ "id": reply }))?;
    assert_eq!(threads(&mut doc)?[0]["comments"].as_array().map(Vec::len), Some(1));
    doc.execute("comment.delete", json!({ "id": thread }))?;
    assert!(threads(&mut doc)?.is_empty());
    doc.execute("edit.undo", json!({}))?;
    assert_eq!(threads(&mut doc)?.len(), 1, "undo brings the thread back");
    // The source never changed.
    assert_eq!(doc.source(), PAGE);
    Ok(())
}

#[test]
fn a_comment_is_written_as_its_caller_and_changed_by_its_author_only() -> Result<(), String> {
    let mut doc = HtmlDocument::open("page.html", PAGE.as_bytes())?;
    let agent = Origin::agent("agent:helper");
    doc.execute_as("comment.add", json!({ "anchor": { "page": "page", "point": { "x": 1, "y": 1 } }, "body": "From the agent" }), &agent)?;
    assert_eq!(threads(&mut doc)?[0]["comments"][0]["author"], agent.principal.as_str());
    let refused = doc.execute_as(
        "comment.add",
        json!({ "anchor": { "page": "page", "point": { "x": 1, "y": 1 } }, "body": "As Bob", "author": "person:bob" }),
        &agent,
    );
    assert!(refused.is_err(), "an agent cannot write as someone else");
    let comment = threads(&mut doc)?[0]["comments"][0]["id"].clone();
    let edit = doc.execute("comment.edit", json!({ "id": comment, "body": "Changed", "author": "person:bob" }));
    assert!(edit.is_err(), "only the author changes a comment");
    Ok(())
}

#[test]
fn an_anchor_is_a_point_of_the_one_page() -> Result<(), String> {
    let mut doc = HtmlDocument::open("page.html", PAGE.as_bytes())?;
    for anchor in [
        json!({ "page": "other", "point": { "x": 1, "y": 1 } }),
        json!({ "page": "page" }),
        json!({ "point": { "x": "a", "y": 1 } }),
        json!({ "ids": ["page"], "point": { "x": 1, "y": 1 } }),
        json!({ "point": [1, 1] }),
        json!({ "point": { "x": 1, "y": 1, "z": 0 } }),
    ] {
        assert!(doc.execute("comment.add", json!({ "anchor": anchor, "body": "x" })).is_err(), "{anchor} is refused");
    }
    assert!(
        doc.execute("comment.add", json!({ "anchor": { "page": "page", "point": { "x": 1, "y": 1 } }, "body": "  " })).is_err(),
        "a blank comment is refused"
    );
    assert!(threads(&mut doc)?.is_empty());
    Ok(())
}

#[test]
fn an_anchor_read_and_written_back_changes_nothing() -> Result<(), String> {
    let mut doc = HtmlDocument::open("page.html", PAGE.as_bytes())?;
    let added =
        doc.execute("comment.add", json!({ "anchor": { "page": "page", "point": { "x": 40.5, "y": 24 }, "label": "Heading" }, "body": "Here" }))?;
    let before = threads(&mut doc)?;
    let anchor = before[0]["anchor"].clone();
    doc.execute("comment.move", json!({ "id": added["id"], "anchor": anchor }))?;
    assert_eq!(threads(&mut doc)?, before, "the anchor comment.list gives, written back by comment.move, changes nothing");
    Ok(())
}

#[test]
fn a_comment_keeps_the_preview_and_its_scripts_state() -> Result<(), String> {
    let source = b"<!doctype html><style>body{margin:0}div{width:64px;height:64px;background:red}</style><div></div><script>document.querySelector('div').onclick=()=>{document.querySelector('div').style.background='#5645d4'}</script>";
    let mut doc = HtmlDocument::open("script.html", source)?;
    doc.execute("preview.click", json!({"x":4,"y":4}))?;
    assert_eq!(&doc.render(0.0, 0.0, 1.0, 32, 32)?[..4], &[86, 69, 212, 255]);
    doc.execute("comment.add", json!({ "anchor": { "page": "page", "point": { "x": 4, "y": 4 } }, "body": "Clicked" }))?;
    assert_eq!(&doc.render(0.0, 0.0, 1.0, 32, 32)?[..4], &[86, 69, 212, 255], "the clicked state stays");
    Ok(())
}

/// A comment written without `created` is dated now, ISO 8601 UTC to the second, by kition-sdk's
/// clock (`kition_kit::comments`), which the page's comments use.
#[test]
fn writes_utc_to_the_second() {
    assert_eq!(kition_kit::comments::iso(0), "1970-01-01T00:00:00Z");
    assert_eq!(kition_kit::comments::iso(1_764_720_000_000), "2025-12-03T00:00:00Z");
    assert_eq!(kition_kit::comments::iso(951_782_400_000 + 3_723_000), "2000-02-29T01:02:03Z");
}

#[test]
fn comment_navigation_uses_the_listed_anchors_without_writing() -> Result<(), String> {
    let mut doc = HtmlDocument::open("page.html", PAGE.as_bytes())?;
    for x in [1, 2] {
        doc.execute("comment.add", json!({"body":format!("Review {x}"), "anchor":{"page":"page","point":{"x":x,"y":24}}}))?;
    }
    let commands = doc.commands();
    for id in ["comment.goto", "comment.next", "comment.previous"] {
        assert!(commands.iter().any(|c| c.id == id && !c.mutates && c.enabled), "{id}");
        assert!(!doc.agent_commands().iter().any(|c| c.id == id), "{id} is for the editor");
    }
    let before = doc.execute("comment.list", json!({}))?;
    let first = &before["threads"][0];
    let second = &before["threads"][1];
    assert_ne!(first["id"], second["id"]);
    let visit = doc.execute("comment.goto", json!({"id":first["id"]}))?;
    assert_eq!(visit, json!({"id":first["id"],"anchor":first["anchor"]}));
    assert_eq!(doc.execute("comment.previous", json!({"id":first["id"]}))?["anchor"], second["anchor"]);
    assert_eq!(doc.execute("comment.next", json!({"id":second["id"]}))?["id"], first["id"]);
    assert!(doc.execute("comment.goto", json!({"id":"missing"})).is_err());
    assert_eq!(doc.execute("comment.list", json!({}))?, before);
    Ok(())
}
