//! Comment threads on a page (`comments`): at a point of the page, beside the source, never in the
//! HTML file; each write is one undo step of its writer, and a comment is changed by its author only.
use super::*;
use kition_kit::session::{KitSessionDocument, TextEdit};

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
    // The HTML file holds the page only; the thread is in the KDM state, and it makes the page dirty
    // so a save writes the KDM state.
    assert_eq!(doc.save(None)?, PAGE.as_bytes());
    assert!(doc.dirty(), "a new comment is a change to save");
    doc.mark_saved();
    assert!(!doc.dirty());
    // Reopened on its KDM state, the thread is there.
    let snapshot = doc.session().snapshot().map_err(|error| error.to_string())?;
    let mut reopened = HtmlDocument::open_with_kdm_state("page.html", PAGE.as_bytes(), &snapshot, &[])?;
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

/// The source of the page the source-range tests comment on, and where "Doors open" is in it.
const CONCERT: &str = "<!doctype html><html><body><h1>Spring concert</h1><p>Doors open at 7.30 pm.</p></body></html>\n";

fn doors(doc: &HtmlDocument) -> (usize, usize) {
    let start = doc.source().find("Doors open at 7.30 pm.").unwrap_or_default();
    (start, start + "Doors open at 7.30 pm.".len())
}

/// The source with `insert` put at character `at` and `delete` characters there taken out.
fn edited(source: &str, at: usize, delete: usize, insert: &str) -> String {
    let chars: Vec<char> = source.chars().collect();
    chars[..at].iter().collect::<String>() + insert + &chars[at + delete..].iter().collect::<String>()
}

#[test]
fn a_thread_sits_on_a_range_of_the_source_and_quotes_it() -> Result<(), String> {
    let mut doc = HtmlDocument::open("page.html", CONCERT.as_bytes())?;
    let (start, end) = doors(&doc);
    let added = doc.execute(
        "comment.add",
        json!({ "anchor": { "ids": ["page"], "field": "source", "range": { "start": start, "end": end } }, "body": "Earlier?" }),
    )?;
    let listed = threads(&mut doc)?;
    assert_eq!(
        listed[0]["anchor"],
        json!({ "ids": ["page"], "field": "source", "range": { "start": start, "end": end }, "quote": "Doors open at 7.30 pm." }),
        "the quote is read from the source when none is given"
    );
    assert_eq!(listed[0]["page"], "page");
    assert!(listed[0].get("orphaned").is_none());
    // Read and written back, it is the same anchor.
    doc.execute("comment.move", json!({ "id": added["id"], "anchor": listed[0]["anchor"] }))?;
    assert_eq!(threads(&mut doc)?, listed);
    // The file is the page alone.
    assert_eq!(doc.save(None)?, CONCERT.as_bytes());
    Ok(())
}

#[test]
fn a_point_of_the_page_quotes_its_element() -> Result<(), String> {
    let mut doc = HtmlDocument::open("page.html", CONCERT.as_bytes())?;
    doc.execute(
        "comment.add",
        json!({ "anchor": { "page": "page", "point": { "x": 30, "y": 30 }, "quote": "Spring concert", "label": "<h1>" }, "body": "Bigger?" }),
    )?;
    assert_eq!(threads(&mut doc)?[0]["anchor"], json!({ "page": "page", "point": { "x": 30, "y": 30 }, "quote": "Spring concert", "label": "<h1>" }));
    Ok(())
}

#[test]
fn a_source_anchor_holds_text_of_the_page_and_nothing_else() -> Result<(), String> {
    let mut doc = HtmlDocument::open("page.html", CONCERT.as_bytes())?;
    let length = CONCERT.chars().count();
    for anchor in [
        json!({ "ids": ["page"], "field": "source" }),
        json!({ "ids": ["page"], "field": "source", "range": { "start": 4, "end": 4 } }),
        json!({ "ids": ["page"], "field": "source", "range": { "start": 5, "end": 2 } }),
        json!({ "ids": ["page"], "field": "source", "range": { "start": 0, "end": length + 1 } }),
        json!({ "ids": ["page"], "field": "source", "range": { "start": -1, "end": 2 } }),
        json!({ "ids": ["page"], "field": "source", "range": { "start": 0, "end": 2, "length": 2 } }),
        json!({ "ids": ["other"], "field": "source", "range": { "start": 0, "end": 2 } }),
        json!({ "ids": ["page", "page"], "field": "source", "range": { "start": 0, "end": 2 } }),
        json!({ "ids": ["page"], "field": "title", "range": { "start": 0, "end": 2 } }),
        json!({ "field": "source", "range": { "start": 0, "end": 2 } }),
        json!({ "ids": ["page"], "field": "source", "range": { "start": 0, "end": 2 }, "point": { "x": 1, "y": 1 } }),
        json!({ "ids": ["page"], "field": "source", "range": { "start": 0, "end": 2 }, "page": "page" }),
        json!({ "ids": ["page"], "field": "source", "range": { "start": 0, "end": 2 }, "quote": 3 }),
        json!({ "page": "page", "point": { "x": 1, "y": 1 }, "quote": "x".repeat(comments::MAX_QUOTE + 1) }),
    ] {
        assert!(doc.execute("comment.add", json!({ "anchor": anchor, "body": "x" })).is_err(), "{anchor} is refused");
    }
    assert!(threads(&mut doc)?.is_empty());
    Ok(())
}

#[test]
fn a_range_of_the_source_follows_its_edits_and_is_kept_when_its_text_is_gone() -> Result<(), String> {
    let mut doc = HtmlDocument::open("page.html", CONCERT.as_bytes())?;
    let (start, end) = doors(&doc);
    doc.execute(
        "comment.add",
        json!({ "anchor": { "ids": ["page"], "field": "source", "range": { "start": start, "end": end } }, "body": "Earlier?" }),
    )?;
    let range = |doc: &mut HtmlDocument| -> Result<(u64, u64), String> {
        let anchor = threads(doc)?[0]["anchor"].clone();
        Ok((anchor["range"]["start"].as_u64().unwrap_or(u64::MAX), anchor["range"]["end"].as_u64().unwrap_or(u64::MAX)))
    };
    let (s, e) = (start as u64, end as u64);
    // Typed inside: wider.
    let source = edited(doc.source(), start + 6, 0, "XYZ");
    doc.execute("file.setSource", json!({ "source": source }))?;
    assert_eq!(range(&mut doc)?, (s, e + 3), "typed inside: wider");
    // Part of it deleted: narrower.
    let source = edited(doc.source(), start + 4, 5, "");
    doc.execute("file.setSource", json!({ "source": source }))?;
    assert_eq!(range(&mut doc)?, (s, e - 2), "deleted inside: narrower");
    // Typed before it: moved; typed right after it: outside.
    let source = edited(doc.source(), start - 3, 0, "Q");
    doc.execute("file.setSource", json!({ "source": source }))?;
    assert_eq!(range(&mut doc)?, (s + 1, e - 1), "typed before: moved");
    let source = edited(doc.source(), end - 1, 0, "!");
    doc.execute("file.setSource", json!({ "source": source }))?;
    assert_eq!(range(&mut doc)?, (s + 1, e - 1), "typed at its end: outside");
    let quote = threads(&mut doc)?[0]["anchor"]["quote"].clone();
    assert_eq!(quote, "Doors open at 7.30 pm.", "the quote is the text when the thread was made");
    // All of it deleted: the thread stays, orphaned, with its quote.
    let source = edited(doc.source(), start + 1, end - start - 2, "");
    doc.execute("file.setSource", json!({ "source": source }))?;
    let gone = threads(&mut doc)?;
    assert_eq!(gone.len(), 1);
    assert_eq!(gone[0]["orphaned"], true, "{gone:?}");
    assert!(gone[0].get("page").is_none());
    assert_eq!(gone[0]["anchor"]["range"], json!({ "start": s + 1, "end": s + 1 }));
    assert_eq!(gone[0]["anchor"]["quote"], quote);
    // Typed where it was, it stays orphaned; undo brings its text and its range back.
    let source = edited(doc.source(), start + 1, 0, "New text");
    doc.execute("file.setSource", json!({ "source": source }))?;
    assert_eq!(threads(&mut doc)?[0]["orphaned"], true);
    doc.execute("edit.undo", json!({}))?;
    doc.execute("edit.undo", json!({}))?;
    assert_eq!(range(&mut doc)?, (s + 1, e - 1), "undo takes the edit and the range's change back together");
    assert!(threads(&mut doc)?[0].get("orphaned").is_none());
    // A replacement of other text (edit.replace) moves it too.
    doc.execute("edit.replace", json!({ "text": "Spring", "replacement": "Late spring", "all": true, "matchCase": true }))?;
    assert_eq!(range(&mut doc)?, (s + 6, e + 4));
    Ok(())
}

/// The comments part holds the beginning alone of a long quote: the comment is on all of its range again when
/// the page is opened from its file, and follows its edits.
#[test]
fn a_comment_on_a_long_passage_is_on_all_of_it_after_the_page_is_opened_again() -> Result<(), String> {
    use kition_kit::kdm::comments_part::{CommentsRole, KitionComments};
    let passage: String = (0..250).map(|n| format!("item {n:03} ")).collect::<String>().chars().take(2_000).collect();
    let source = format!("<p>{passage}</p>\n");
    let on = |doc: &mut HtmlDocument| -> Result<String, String> {
        let thread = threads(doc)?.first().cloned().ok_or("the comment is there")?;
        assert!(thread.get("orphaned").is_none(), "{thread}");
        let at = |name: &str| thread["anchor"]["range"][name].as_u64().and_then(|at| usize::try_from(at).ok()).ok_or("a range");
        let (start, end) = (at("start")?, at("end")?);
        Ok(doc.source().chars().skip(start).take(end - start).collect())
    };
    let mut doc = HtmlDocument::open("page.html", source.as_bytes())?;
    let anchor = json!({ "ids": ["page"], "field": "source", "range": { "start": 3, "end": 2_003 } });
    doc.execute("comment.add", json!({ "anchor": anchor, "body": "All of it?" }))?;
    assert_eq!(on(&mut doc)?, passage);
    let listed = doc.execute("comment.list", json!({}))?;
    let part = KitionComments::from_list(CommentsRole::Home, &"0".repeat(64), &listed)?;
    let snapshot = doc.session().snapshot().map_err(|error| error.to_string())?;
    for mut opened in
        [HtmlDocument::open("page.html", source.as_bytes())?, HtmlDocument::open_with_kdm_state("page.html", source.as_bytes(), &snapshot, &[])?]
    {
        KitSessionDocument::reconcile_comments(&mut opened, &part)?;
        assert_eq!(on(&mut opened)?, passage);
        assert!(!opened.dirty());
        opened.execute("file.setSource", json!({ "source": format!("<h1>List</h1>{source}") }))?;
        assert_eq!(on(&mut opened)?, passage);
    }
    Ok(())
}

#[test]
fn a_range_moves_widens_narrows_and_empties() {
    let at = |index: usize, delete: usize, insert: &str| TextEdit { index, delete, insert: insert.to_owned() };
    // "quick" is 4..9 of "the quick brown fox".
    assert_eq!(comments::follow_range(&[at(0, 0, "a ")], (4, 9)), (6, 11), "typed before: moves");
    assert_eq!(comments::follow_range(&[at(7, 0, "XX")], (4, 9)), (4, 11), "typed inside: widens");
    assert_eq!(comments::follow_range(&[at(5, 3, "")], (4, 9)), (4, 6), "deleted inside: narrows");
    assert_eq!(comments::follow_range(&[at(4, 0, "X")], (4, 9)), (5, 10), "typed at its start: outside");
    assert_eq!(comments::follow_range(&[at(9, 0, "X")], (4, 9)), (4, 9), "typed at its end: outside");
    assert_eq!(comments::follow_range(&[at(2, 4, "")], (4, 9)), (2, 5), "its start deleted with what is before it: narrows");
    assert_eq!(comments::follow_range(&[at(4, 5, "")], (4, 9)), (4, 4), "all of it deleted: empty where it was");
    assert_eq!(comments::follow_range(&[at(2, 9, "")], (4, 9)), (2, 2), "deleted with more around it");
    assert_eq!(comments::follow_range(&[at(5, 2, "ZZZZ")], (4, 9)), (4, 11), "part of it replaced: the new text is inside");
    assert_eq!(comments::follow_range(&[at(0, 1, "T"), at(16, 3, "FOX")], (4, 9)), (4, 9), "changed on both sides");
    assert_eq!(comments::follow_range(&[at(0, 0, "é"), at(12, 0, "XY")], (4, 9)), (5, 10), "characters, not bytes; after it: still");
}

#[test]
fn the_element_under_a_point_is_read_for_a_new_comment() -> Result<(), String> {
    let page = "<!doctype html><style>body{margin:0}h1{margin:0;height:40px;font-size:20px}</style><h1>Spring  concert</h1>";
    let mut doc = HtmlDocument::open("page.html", page.as_bytes())?;
    doc.set_viewport(200, 120, false)?;
    let found: Value =
        serde_json::from_str(&doc.element_at(10.0, 10.0)?.ok_or("an element under the heading")?).map_err(|error| error.to_string())?;
    assert_eq!(found["tag"], "h1");
    assert_eq!(found["text"], "Spring concert");
    assert_eq!((found["y"].as_f64(), found["height"].as_f64()), (Some(0.0), Some(40.0)));
    assert_eq!(doc.element_at(10.0, 110.0)?, None, "over the page itself");
    assert_eq!(doc.revision(), 0, "reading changes nothing");
    Ok(())
}
