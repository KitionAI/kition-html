//! The characters a page may hold and the files that open as one: control characters like any
//! other in a page with tags, none that is not UTF-8, text before the first tag, an emptied file as an
//! empty page, no file of another name; and how large a replace may make a page.
use super::*;

#[test]
fn a_page_may_hold_control_characters() -> Result<(), String> {
    for text in ["<p>one\u{c}two</p>\n", "\u{feff}<p>\u{1b}[0m\u{1}\u{7f}</p>\r\n"] {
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

/// The file of a template begins with the template's own words, and a person types before the first tag
/// of a page.
#[test]
fn a_page_may_begin_with_text_before_its_markup() -> Result<(), String> {
    for text in ["{% extends \"base.html\" %}\n<p>Fair</p>\n", "Welcome<br>\n", "\u{feff}{{title}} <b>x</b>", "Welcome", "{{title}}"] {
        let mut page = HtmlDocument::open("page.html", text.as_bytes()).map_err(|error| format!("{text:?}: {error}"))?;
        assert_eq!((page.source(), page.save(None)?.as_slice()), (text, text.as_bytes()));
        page.render_png().map_err(|error| format!("{text:?}: {error}"))?;
        page.execute("file.setSource", json!({ "source": format!("Dear {text}") }))?;
        assert_eq!(page.source(), format!("Dear {text}"));
    }
    Ok(())
}

/// Text alone is a page too: the one left when the tags were deleted, or their typing undone, is saved
/// and opens again.
#[test]
fn a_page_without_any_tag_is_saved_and_opens_again() -> Result<(), String> {
    let mut page = HtmlDocument::open("page.html", b"")?;
    page.execute("file.setSource", json!({ "source": "Saturday, 8 pm" }))?;
    page.execute("file.setSource", json!({ "source": "<p>Saturday, 8 pm</p>" }))?;
    page.execute("edit.undo", json!({}))?;
    let saved = page.save(None)?;
    assert_eq!(saved, b"Saturday, 8 pm");
    let again = HtmlDocument::open("page.html", &saved)?;
    assert_eq!(again.source(), "Saturday, 8 pm");
    assert_eq!(again.render_png()?, page.render_png()?);
    let stored = page.session().snapshot().map_err(|error| error.to_string())?;
    assert_eq!(HtmlDocument::open_file_with_kdm_state("page.html", &saved, &stored, &[])?.source(), "Saturday, 8 pm");
    Ok(())
}

/// A page saved in GB18030, which is not UTF-8.
const GB18030: &[u8] = b"<!doctype html><title>\xc4\xe3\xba\xc3</title><p>\xc4\xe3\xba\xc3, world</p>\n";

/// Neither GB18030 nor UTF-16, whose text in Latin letters is valid UTF-8 with a null character
/// after each: a character typed into it would shift every one after it.
#[test]
fn a_page_in_another_encoding_is_refused_and_says_so() -> Result<(), String> {
    let utf16: Vec<u8> = "<p>Hello</p>".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let marked: Vec<u8> = [0xff, 0xfe].into_iter().chain(utf16.iter().copied()).collect();
    let stored = HtmlDocument::open("page.html", b"<p>Before</p>")?.session().snapshot().map_err(|error| error.to_string())?;
    for bytes in [GB18030, &utf16, &marked] {
        for opened in [
            HtmlDocument::open("page.html", bytes),
            HtmlDocument::open_with_kdm_state("page.html", bytes, &stored, &[]),
            HtmlDocument::open_with_kdm_state("page.html", bytes, b"damaged", &[]),
        ] {
            let error = opened.err().unwrap_or_default();
            assert!(error.contains("must be UTF-8"), "{error}");
        }
    }
    let mut page = HtmlDocument::open("page.html", b"<p>Before</p>")?;
    assert!(page.execute("file.setSource", json!({ "source": "<p>\u{0}</p>" })).is_err());
    assert_eq!(page.source(), "<p>Before</p>");
    Ok(())
}

/// A file is a page by its name, as its host picks the kit by it, and by its text: one without any tag that
/// holds control characters is the data of another program.
#[test]
fn a_file_that_is_no_page_by_its_name_or_its_text_is_refused() -> Result<(), String> {
    let stored = HtmlDocument::open("page.html", b"<p>Before</p>")?.session().snapshot().map_err(|error| error.to_string())?;
    let opened = |name: &str, bytes: &[u8]| {
        [
            HtmlDocument::open(name, bytes),
            HtmlDocument::open_with_kdm_state(name, bytes, &stored, &[]),
            HtmlDocument::open_with_kdm_state(name, bytes, b"damaged", &[]),
        ]
    };
    for name in ["accounts.csv", "page.txt", "page.html.bak", "page", "html"] {
        for page in opened(name, b"name,amount\nAnn,3\n") {
            let error = page.err().unwrap_or_default();
            assert!(error.starts_with("unsupported-format:") && error.contains(name), "{name}: {error}");
        }
    }
    for name in ["Page.HTML", "a.b.htm"] {
        for page in opened(name, b"name,amount\nAnn,3\n") {
            assert_eq!(page.map_err(|error| format!("{name}: {error}"))?.source(), "name,amount\nAnn,3\n");
        }
    }
    let mut edited = HtmlDocument::open("page.html", b"<p>Before</p>")?;
    for text in ["\u{1}\u{2}Ann\u{1f}3", "\u{1b}[31mred\u{1b}[0m", "Ann\u{7f}", "Ann\u{90}"] {
        for page in opened("page.html", text.as_bytes()) {
            let error = page.err().unwrap_or_default();
            assert!(error.contains("no HTML page"), "{text:?}: {error}");
        }
        assert!(edited.execute("file.setSource", json!({ "source": text })).is_err(), "{text:?} is not saved either");
    }
    // White space is no control character of that kind.
    let text = "Ann\tBen\r\n\u{c}Cleo\u{b}Dan\u{85}Eve\n";
    for page in opened("page.html", text.as_bytes()) {
        assert_eq!(page.map_err(|error| format!("{text:?}: {error}"))?.source(), text);
    }
    Ok(())
}

/// The operations of the object model, and a draft, leave a page that opens again too.
#[test]
fn what_would_not_open_again_comes_into_a_page_in_no_way() -> Result<(), String> {
    let before = "<p>\u{1b}X";
    let mut page = HtmlDocument::open("page.html", before.as_bytes())?;
    let cut = json!({ "ops": [{ "op": "text.delete", "target": "root", "field": "source", "index": 0, "count": 3 }] });
    let error = kition_kit::session::model::session_batch(&mut page, &cut, false).map(drop).map_err(|error| error.message);
    assert!(error.is_err_and(|error| error.contains("no HTML page")));
    assert_eq!((page.source(), page.dirty()), (before, false), "the batch is taken back whole");

    // A draft whose page would not open again: its writer checked nothing.
    let agent = Origin::agent("agent:test");
    let mut page = HtmlDocument::open("page.html", b"<p>X")?;
    let draft_of = |page: &HtmlDocument| -> Result<HtmlDocument, String> {
        HtmlDocument::open_with_kdm_state("page.html", b"<p>X", &page.session().snapshot().map_err(|error| error.to_string())?, &[])
    };
    let mut draft = draft_of(&page)?;
    let since = draft.session().version().encode();
    draft.session_mut().execute(&agent, |model, tx| model::write_source(tx, model.source(), "X\u{1b}"))?;
    let changes = kition_kit::session::__export_changes(&draft, &since)?;
    let error = KitSessionDocument::merge_changes(&mut page, &changes, &agent).map(drop);
    assert!(error.is_err_and(|error| error.contains("no HTML page")));
    assert_eq!((page.source(), page.dirty()), ("<p>X", false));

    // The draft puts a control character into a page whose tags the person takes out meanwhile: the two are not
    // put together.
    let mut draft = draft_of(&page)?;
    let since = draft.session().version().encode();
    draft.execute_as("file.setSource", json!({ "source": "<p>X\u{1b}" }), &agent)?;
    let changes = kition_kit::session::__export_changes(&draft, &since)?;
    page.execute("file.setSource", json!({ "source": "X" }))?;
    assert!(KitSessionDocument::merge_changes(&mut page, &changes, &agent).is_err());
    assert_eq!(page.source(), "X");
    page.execute("edit.undo", json!({}))?;
    KitSessionDocument::merge_changes(&mut page, &changes, &agent)?;
    assert_eq!(page.source(), "<p>X\u{1b}");
    Ok(())
}

/// The size of a file is looked at before its bytes are.
#[test]
fn a_file_over_the_limit_is_too_large_in_any_encoding() {
    let bytes = vec![0xff; model::MAX_SOURCE_BYTES + 1];
    let error = HtmlDocument::open("page.html", &bytes).err().unwrap_or_default();
    assert!(error.starts_with("too-large:"), "{error}");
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
    // Its stored state damaged: the file is what there is.
    assert_eq!(HtmlDocument::open_file_with_kdm_state("page.html", b"", b"damaged", &[])?.source(), "");
    assert!(HtmlDocument::open_with_kdm_state("page.html", b"", b"damaged", &[]).is_err());
    Ok(())
}
