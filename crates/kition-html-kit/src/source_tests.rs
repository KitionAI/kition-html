//! The characters a page may hold and the files that open as one: control characters like any
//! other, a file that is not UTF-8 as a page nothing changes, an emptied file as an empty page; and
//! how large a replace may make a page.
use super::*;
use kition_kit::session::KitSessionDocument;

#[test]
fn a_page_may_hold_control_characters() -> Result<(), String> {
    for text in ["<p>one\u{c}two</p>\n", "\u{feff}<p>\u{1b}[0m\u{0}\u{7f}</p>\r\n"] {
        let page = HtmlDocument::open("page.html", text.as_bytes()).map_err(|error| format!("{text:?}: {error}"))?;
        assert_eq!(page.source(), text);
        assert_eq!(page.save(None)?, text.as_bytes(), "{text:?} is saved as it was");
        page.render_png().map_err(|error| format!("{text:?}: {error}"))?;
        // Typed into a page, and in the file of a page the host keeps the state of.
        let mut typed = HtmlDocument::open("page.html", b"<p>Before</p>")?;
        typed.execute("file.setSource", json!({ "source": text })).map_err(|error| format!("{text:?}: {error}"))?;
        assert_eq!(typed.source(), text);
        assert_eq!(typed.execute("edit.undo", json!({}))?["done"], true);
        let stored = typed.session().snapshot().map_err(|error| error.to_string())?;
        assert_eq!(HtmlDocument::open_with_kdm_state("page.html", text.as_bytes(), &stored, &[])?.source(), text);
    }
    Ok(())
}

/// A page saved in GB18030, which is not UTF-8.
const GB18030: &[u8] = b"<!doctype html><title>\xc4\xe3\xba\xc3</title><p>\xc4\xe3\xba\xc3, world</p>\n";

#[test]
fn a_page_that_is_not_utf8_opens_read_only_and_saves_its_bytes() -> Result<(), String> {
    let stored = HtmlDocument::open("page.html", b"<p>Before</p>")?.session().snapshot().map_err(|error| error.to_string())?;
    for mut page in [HtmlDocument::open("page.html", GB18030)?, HtmlDocument::open_with_kdm_state("page.html", GB18030, &stored, &[])?] {
        assert!(page.source().contains(", world</p>"), "what can be read is shown: {}", page.source());
        assert_eq!(page.inspect()?["readOnly"], true);
        for (command, params) in [
            ("file.setSource", json!({ "source": "<p>New</p>" })),
            ("edit.replace", json!({ "text": "world", "replacement": "page", "all": true })),
            ("comment.add", json!({ "anchor": { "page": "page", "point": { "x": 1, "y": 1 } }, "body": "Hello" })),
        ] {
            let error = page.execute(command, params).err().unwrap_or_default();
            assert!(error.starts_with("read-only:") && error.contains("UTF-8"), "{command}: {error}");
            assert!(page.commands().iter().any(|listed| listed.id == command && !listed.enabled), "{command} is not offered");
        }
        // Nor does a draft made of it write on it: its file could not hold the change.
        let (since, state) = (kition_kit::session::__version(&page), page.session().snapshot().map_err(|error| error.to_string())?);
        let mut draft = HtmlDocument::open_with_kdm_state("page.html", &[], &state, &[])?;
        draft.execute("file.setSource", json!({ "source": "<p>New</p>" }))?;
        let changes = kition_kit::session::__export_changes(&draft, &since)?;
        assert!(page.merge_changes(&changes, &Origin::agent("agent:test")).err().unwrap_or_default().starts_with("read-only:"));
        assert_eq!(page.execute("edit.find", json!({ "text": "world" }))?["count"], 1, "it can be read");
        assert!(!page.dirty());
        assert_eq!(page.save(None)?, GB18030, "its bytes are saved as they were");
    }
    // A page that is UTF-8 says nothing of it.
    assert!(HtmlDocument::open("page.html", b"<p>Hello</p>")?.inspect()?.get("readOnly").is_none());
    Ok(())
}

#[test]
fn a_file_that_is_not_utf8_is_not_written_on_the_open_page() -> Result<(), String> {
    let mut page = HtmlDocument::open("page.html", b"<p>Before</p>")?;
    let incoming = HtmlDocument::open("page.html", GB18030)?;
    assert!(!page.reconcile_reread(&incoming)?, "the host opens the file instead");
    assert_eq!(page.source(), "<p>Before</p>");
    let mut damaged = HtmlDocument::open("page.html", GB18030)?;
    assert!(!damaged.reconcile_reread(&HtmlDocument::open("page.html", b"<p>After</p>")?)?);
    Ok(())
}

/// Every one of 131,072 matches would become 8 MiB of text, a terabyte in all: the size is known
/// before any of it is written.
#[test]
fn a_replace_all_over_the_limit_is_refused_before_it_is_built() -> Result<(), String> {
    let source = "x ".repeat(131_072);
    let mut page = HtmlDocument::open("page.html", format!("<p>{source}</p>").as_bytes())?;
    let before = page.source().to_owned();
    let replacement = "y".repeat(8 * 1024 * 1024);
    let error = page.execute("edit.replace", json!({ "text": "x", "replacement": replacement, "all": true })).err().unwrap_or_default();
    assert!(error.starts_with("too-large:") && error.contains("at most 8 MB"), "{error}");
    assert_eq!(page.source(), before);
    // One of them alone is over the limit too, and what fits is replaced.
    page.execute("edit.find", json!({ "text": "x" }))?;
    let error = page.execute("edit.replace", json!({ "text": "x", "replacement": replacement })).err().unwrap_or_default();
    assert!(error.starts_with("too-large:"), "{error}");
    let answer = page.execute("edit.replace", json!({ "text": "x", "replacement": "yes", "all": true }))?;
    assert_eq!((answer["replaced"].as_u64(), answer["count"].as_u64()), (Some(131_072), Some(0)));
    assert_eq!(page.source(), before.replace('x', "yes"));
    Ok(())
}

/// The host keeps the page's state beside the file. A file it read that is empty now was emptied;
/// without a file the state alone is the page.
#[test]
fn a_page_emptied_while_it_was_closed_opens_empty() -> Result<(), String> {
    let page = HtmlDocument::open("page.html", b"<p>Before</p>")?;
    let stored = page.session().snapshot().map_err(|error| error.to_string())?;
    let emptied = HtmlDocument::open_file_with_kdm_state("page.html", b"", &stored, &[])?;
    assert_eq!(emptied.source(), "");
    assert_eq!(emptied.save(None)?, b"");
    assert_eq!(emptied.doc_id(), page.doc_id(), "the page keeps its identity");
    assert!(!emptied.dirty());
    assert_eq!(HtmlDocument::open_file_with_kdm_state("page.html", b"<p>After</p>", &stored, &[])?.source(), "<p>After</p>");
    assert_eq!(HtmlDocument::open_with_kdm_state("page.html", b"", &stored, &[])?.source(), "<p>Before</p>");
    Ok(())
}
