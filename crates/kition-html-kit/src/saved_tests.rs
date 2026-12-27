//! What is unsaved: a page is, unless it is what its file and the comments the host stored for it hold
//! (engine contract E4).
use super::*;
use kition_kit::kdm::comments_part::{CommentsRole, KitionComments};
use kition_kit::session::model::session_batch;

const FILE: &str = "<h1>Spring concert</h1>\n";
const MINE: &str = "<h1>Spring concert</h1>\n<p>Doors open at 7.30 pm.</p>\n";
const THEIRS: &str = "<h1>Summer concert</h1>\n";

fn page() -> Result<HtmlDocument, String> {
    HtmlDocument::open("page.html", FILE.as_bytes())
}

/// The same page open elsewhere: another copy of the document `doc` is.
fn page_on(doc: &HtmlDocument) -> Result<HtmlDocument, String> {
    HtmlDocument::open_with_kdm_state("page.html", FILE.as_bytes(), &doc.session().snapshot().map_err(|error| error.to_string())?, &[])
}

fn write(doc: &mut HtmlDocument, source: &str) -> Result<(), String> {
    doc.execute("file.setSource", json!({ "source": source })).map(|_| ())
}

fn undo(doc: &mut HtmlDocument) -> Result<(), String> {
    let done = doc.execute("edit.undo", json!({}))?["done"].clone();
    if done == true { Ok(()) } else { Err("nothing to undo".into()) }
}

/// The host reads the file again, as kition-headless does of a page without unsaved changes.
fn read_again(doc: &mut HtmlDocument, source: &str) -> Result<(), String> {
    let fresh = HtmlDocument::open("page.html", source.as_bytes())?;
    if !doc.reconcile_reread(&fresh)? {
        return Err("the page takes no file read again".into());
    }
    Ok(())
}

/// The comment part the host stores for the page `doc`.
fn stored_comments(doc: &mut HtmlDocument) -> Result<KitionComments, String> {
    let listed = doc.execute("comment.list", json!({}))?;
    KitionComments::from_list(CommentsRole::Home, &"0".repeat(64), &listed)
}

fn comment(doc: &mut HtmlDocument, body: &str) -> Result<(), String> {
    doc.execute("comment.add", json!({ "anchor": { "page": "page", "point": { "x": 10, "y": 10 } }, "body": body })).map(|_| ())
}

/// A save whose write failed is no save: the source it gave is not what the file holds, also not once the
/// file is read again.
#[test]
fn a_save_that_failed_leaves_the_file_as_it_was() -> Result<(), String> {
    let mut doc = page()?;
    write(&mut doc, MINE)?;
    doc.save(None)?;
    doc.save_dropped();
    assert!(doc.dirty());
    undo(&mut doc)?;
    assert!(!doc.dirty(), "the page is what the file holds");

    // One that nobody told of.
    write(&mut doc, MINE)?;
    doc.save(None)?;
    undo(&mut doc)?;
    assert!(doc.dirty(), "the bytes may yet be written, so no host reads the file again");
    doc.save_dropped();
    assert!(!doc.dirty());
    read_again(&mut doc, THEIRS)?;
    assert_eq!(doc.source(), THEIRS);
    assert!(!doc.dirty());
    write(&mut doc, MINE)?;
    assert!(doc.dirty(), "the file does not hold what the failed save gave");
    undo(&mut doc)?;
    assert_eq!(doc.source(), THEIRS);
    assert!(!doc.dirty());
    Ok(())
}

/// The file says nothing of the comments: one that is not saved yet is unsaved after the file was read
/// again, and an undo of it leaves what the file holds.
#[test]
fn a_file_read_again_beside_a_change_leaves_the_change_unsaved() -> Result<(), String> {
    let mut doc = page()?;
    comment(&mut doc, "Bigger?")?;
    read_again(&mut doc, THEIRS)?;
    assert_eq!(doc.source(), THEIRS);
    assert!(doc.dirty(), "the comment is kept nowhere");
    undo(&mut doc)?;
    assert_eq!(doc.source(), THEIRS);
    doc.save(None)?;
    doc.mark_saved();
    assert!(!doc.dirty());
    Ok(())
}

/// The comments the host stored are no edit of the page they come into.
#[test]
fn comments_the_host_stored_are_no_edit() -> Result<(), String> {
    let mut commented = page()?;
    comment(&mut commented, "Bigger?")?;
    let part = stored_comments(&mut commented)?;
    let mut doc = page()?;
    KitSessionDocument::reconcile_comments(&mut doc, &part)?;
    assert_eq!(doc.execute("comment.list", json!({}))?["threads"][0]["comments"][0]["body"], "Bigger?");
    assert!(!doc.dirty());
    write(&mut doc, MINE)?;
    assert!(doc.dirty());
    undo(&mut doc)?;
    assert!(!doc.dirty());
    // An edit made before they came is still unsaved.
    let mut doc = page()?;
    write(&mut doc, MINE)?;
    KitSessionDocument::reconcile_comments(&mut doc, &part)?;
    assert!(doc.dirty());
    Ok(())
}

/// The answer to a live submission leaves a page that was undone to its file as saved as it was.
#[test]
fn what_the_room_answers_leaves_a_page_undone_to_its_file_saved() -> Result<(), String> {
    let mut doc = page()?;
    let answer = |doc: &mut HtmlDocument, seq: u64, changes: Vec<u8>| {
        LiveRequest::Accept(seq, changes).through(|key| KitSessionDocument::import_changes(doc, key), str::to_owned)
    };
    doc.session_mut().start_live(0)?;
    write(&mut doc, MINE)?;
    let first = doc.session().export_live()?;
    undo(&mut doc)?;
    assert!(!doc.dirty(), "the page is what its file holds");
    answer(&mut doc, 1, first)?;
    assert!(!doc.dirty(), "the answer changed nothing");
    let second = doc.session().export_live()?;
    answer(&mut doc, 2, second)?;
    assert_eq!(doc.source(), FILE);
    assert!(!doc.dirty());
    Ok(())
}

/// A page that takes in another person's edit and then its undo is what its file holds.
#[test]
fn an_edit_of_another_person_and_its_undo_leave_nothing_unsaved() -> Result<(), String> {
    let mut theirs = page()?;
    let mut doc = page_on(&theirs)?;
    for (step, unsaved) in [(true, true), (false, false)] {
        let since = doc.session().version().encode();
        if step {
            write(&mut theirs, MINE)?
        } else {
            undo(&mut theirs)?
        }
        let changes = kition_kit::session::__export_changes(&theirs, &since)?;
        KitSessionDocument::import_changes(&mut doc, &changes)?;
        assert_eq!(doc.source(), if step { MINE } else { FILE });
        assert_eq!(doc.dirty(), unsaved);
    }
    Ok(())
}

/// An edit through the object model (`model/batch`, what extensions and workspace scripts use) is an
/// edit like a command's.
#[test]
fn a_batch_is_an_unsaved_change_the_preview_shows() -> Result<(), String> {
    let mut doc = page()?;
    let (revision, before) = (doc.revision(), doc.render_png()?);
    let ops = json!({ "ops": [{ "op": "text.insert", "target": "root", "field": "source", "index": 4, "text": "The " }] });
    session_batch(&mut doc, &ops, false).map_err(|error| error.message)?;
    assert_eq!(doc.source(), "<h1>The Spring concert</h1>\n");
    assert!(doc.dirty());
    assert!(doc.revision() > revision);
    assert_ne!(doc.render_png()?, before);
    undo(&mut doc)?;
    assert!(!doc.dirty());
    Ok(())
}
