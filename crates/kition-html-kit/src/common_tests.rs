//! The common commands of KitCommon 1.0 on a page: find and replace in the source, the file's
//! inspection, its properties, and its picture for an agent.
use super::*;
use base64::Engine as _;

const PAGE: &str = "<!doctype html>\n<html><head><title>Spring\n  fair</title></head>\n<body><p>Fair day: the fair opens at ten. Unfair? No.</p><p>Caf\u{e9} \u{1f338} fair</p></body></html>\n";

fn page() -> Result<HtmlDocument, String> {
    let mut doc = HtmlDocument::open("Fair.html", PAGE.as_bytes())?;
    doc.set_viewport(320, 200, false)?;
    Ok(doc)
}

/// The text a find answer's `start` and `end` (UTF-16 code units) cover in `source`.
fn shown(source: &str, answer: &Value) -> String {
    let units: Vec<u16> = source.encode_utf16().collect();
    let (start, end) = (answer["start"].as_u64().unwrap_or(0) as usize, answer["end"].as_u64().unwrap_or(0) as usize);
    String::from_utf16_lossy(&units[start..end])
}

#[test]
fn find_goes_through_the_matches_and_wraps_around() -> Result<(), String> {
    let mut doc = page()?;
    let first = doc.execute("edit.find", json!({ "text": "fair" }))?;
    assert_eq!((first["count"].as_u64(), first["current"].as_u64()), (Some(5), Some(1)), "{first}");
    assert_eq!(shown(PAGE, &first), "fair");
    // Typing the query longer keeps the match it is on.
    let longer = doc.execute("edit.find", json!({ "text": "fair</t" }))?;
    assert_eq!((longer["count"].as_u64(), longer["current"].as_u64()), (Some(1), Some(1)), "{longer}");
    let mut seen = Vec::new();
    for _ in 0..6 {
        seen.push(doc.execute("edit.find", json!({ "text": "fair" }))?["current"].as_u64().unwrap_or(0));
    }
    assert_eq!(seen, [1, 2, 3, 4, 5, 1]);
    assert_eq!(doc.execute("edit.find", json!({ "text": "fair", "backward": true }))?["current"], 5);
    assert_eq!(doc.execute("edit.find", json!({ "text": "fair", "backward": true }))?["current"], 4);
    // The emoji before the last match counts two UTF-16 units.
    let last = doc.execute("edit.find", json!({ "text": "fair" }))?;
    assert_eq!((last["current"].as_u64(), shown(PAGE, &last).as_str()), (Some(5), "fair"));
    assert_eq!(last["end"].as_u64(), PAGE.find(" fair</p>").map(|at| (PAGE[..at].encode_utf16().count() + 5) as u64));
    assert!(!doc.dirty());
    Ok(())
}

#[test]
fn find_matches_case_and_whole_words_when_asked() -> Result<(), String> {
    let mut doc = page()?;
    assert_eq!(doc.execute("edit.find", json!({ "text": "fair", "matchCase": true }))?["count"], 4);
    assert_eq!(doc.execute("edit.find", json!({ "text": "fair", "wholeWord": true }))?["count"], 4);
    assert_eq!(doc.execute("edit.find", json!({ "text": "FAIR", "matchCase": true, "wholeWord": true }))?["count"], 0);
    assert_eq!(doc.execute("edit.find", json!({ "text": "CAF\u{c9}" }))?["count"], 1);
    let none = doc.execute("edit.find", json!({ "text": "absent" }))?;
    assert_eq!((none["count"].as_u64(), none["current"].as_u64(), none.get("start")), (Some(0), Some(0), None));
    assert!(doc.execute("edit.find", json!({ "text": "" })).is_err());
    assert!(doc.execute("edit.find", json!({ "text": "fair", "matchCase": "yes" })).is_err());
    Ok(())
}

#[test]
fn replace_takes_the_match_shown_then_all_as_one_step_each() -> Result<(), String> {
    let mut doc = page()?;
    // Nothing shown yet: Replace shows the first match and replaces nothing.
    let first = doc.execute("edit.replace", json!({ "text": "fair", "replacement": "market" }))?;
    assert_eq!((first["current"].as_u64(), first["replaced"].as_u64()), (Some(1), Some(0)), "{first}");
    assert!(!doc.dirty());
    let next = doc.execute("edit.replace", json!({ "text": "fair", "replacement": "market" }))?;
    assert_eq!((next["count"].as_u64(), next["current"].as_u64(), next["replaced"].as_u64()), (Some(4), Some(1), Some(1)), "{next}");
    assert!(doc.source().contains("<title>Spring\n  market</title>"));
    assert_eq!(shown(doc.source(), &next), "Fair");
    let all = doc.execute("edit.replace", json!({ "text": "fair", "replacement": "fair market", "all": true, "matchCase": true }))?;
    assert_eq!((all["replaced"].as_u64(), all["count"].as_u64(), all["current"].as_u64()), (Some(3), Some(3), Some(0)), "{all}");
    assert!(doc.source().contains("the fair market opens"));
    doc.execute("edit.undo", json!({}))?;
    assert!(doc.source().contains("the fair opens") && doc.source().contains("market</title>"));
    doc.execute("edit.undo", json!({}))?;
    assert_eq!(doc.source(), PAGE);
    Ok(())
}

#[test]
fn inspect_and_properties_read_the_page() -> Result<(), String> {
    let doc = page()?;
    let inspected = doc.execute_read("file.inspect")?;
    assert_eq!(inspected["title"], "Spring fair");
    assert_eq!(inspected["source"], PAGE);
    assert_eq!(inspected["bytes"].as_u64(), Some(PAGE.len() as u64));
    assert_eq!(inspected["lines"], 4);
    let properties = doc.execute_read("file.properties")?;
    assert_eq!(properties["metadata"], json!({}));
    assert_eq!(properties["facts"][0], json!({ "label": "Title", "value": "Spring fair" }));
    assert_eq!(properties["facts"][3], json!({ "label": "Lines", "value": "4" }));
    let untitled = HtmlDocument::open("Plain.html", b"<p>No title</p>")?;
    assert_eq!(untitled.execute_read("file.inspect")?["title"], Value::Null);
    Ok(())
}

#[test]
fn render_draws_the_viewport_within_max_size() -> Result<(), String> {
    let doc = page()?;
    for (params, size) in [(json!({}), (320, 200)), (json!({ "scale": 2 }), (640, 400)), (json!({ "maxSize": 160 }), (160, 100))] {
        let picture = doc.execute_read_with("file.render", params.clone())?;
        assert_eq!((picture["width"].as_u64(), picture["height"].as_u64()), (Some(size.0), Some(size.1)), "{params}");
        let png = base64::engine::general_purpose::STANDARD.decode(picture["png"].as_str().unwrap_or("")).map_err(|error| error.to_string())?;
        assert_eq!(&png[1..4], b"PNG");
    }
    assert!(doc.execute_read_with("file.render", json!({ "scale": 3 })).is_err());
    assert!(doc.execute_read_with("file.render", json!({ "maxSize": 8 })).is_err());
    assert!(doc.execute_read_with("file.render", json!({ "target": {} })).is_err());
    Ok(())
}

#[test]
fn the_common_commands_have_their_common_names() -> Result<(), String> {
    let doc = page()?;
    let commands = doc.commands();
    for id in ["file.inspect", "file.render", "file.properties", "edit.find", "edit.replace"] {
        let command = commands.iter().find(|command| command.id == id).ok_or(format!("no {id}"))?;
        assert_eq!(command.mutates, id == "edit.replace", "{id}");
    }
    Ok(())
}

impl HtmlDocument {
    /// Runs a command that only reads, on a copy, so the test keeps `&self`.
    fn execute_read(&self, command: &str) -> Result<Value, String> {
        self.execute_read_with(command, json!({}))
    }

    fn execute_read_with(&self, command: &str, params: Value) -> Result<Value, String> {
        let mut copy = HtmlDocument::open("Copy.html", self.source().as_bytes())?;
        copy.set_viewport(self.options.width, self.options.height, false)?;
        copy.execute(command, params)
    }
}
