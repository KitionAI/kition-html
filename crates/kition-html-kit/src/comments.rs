//! Comment threads on a page (KitModel M23, KitCommon CM-C) through kition-sdk's one
//! implementation of the comment commands (`kition_kit::comments`): `comment.list`, `comment.add`,
//! `comment.reply`, `comment.edit`, `comment.resolve`, `comment.move` and `comment.delete`, with the
//! ids (`thread:…`, `comment:…`), answers, author and time the SDK gives every kit. The threads are
//! the shared `CommentThread` and `Comment` objects, beside the page's source in the KDM state; the
//! HTML file never holds them.
//!
//! The page gives only its anchor ([`PageAnchors`]), written as `comment.list` reads it, in one of
//! two forms (the catalogue offers agents the first; the editor writes both, for what a person
//! points at):
//! - a point of the rendered page, `{ page: "page", point: { x, y }, quote?, label? }`, `point` in
//!   CSS pixels from the page's top-left corner (as `preview.click` takes them); `quote` is the
//!   text of the element there when the thread was made;
//! - a range of the page's source, `{ ids: ["page"], field: "source", range: { start, end },
//!   quote?, label? }`, the characters `[start, end)` of the source (as `edit.find` counts them);
//!   `quote` is the text the range held when the thread was made (read from the source when it is
//!   not given). The range follows the source's edits ([`follow_source`]): an edit before it moves
//!   it, typing inside it widens it, deleting in it narrows it; once all its text is gone it is
//!   empty and the thread is `orphaned`, kept with its quote.
//!
//! A point names no element: the page's elements have no identity that lasts from one source to
//! the next (the model holds the source text only), so a thread on a point stays at its point.

use kition_kit::KitCommand;
use kition_kit::comments::{self, Anchors};
use kition_kit::kdm::comment::{self as kdm_comment, AnchorPoint, AnchorRange, CommentAnchor};
use kition_kit::kdm::{KdmState, Tx};
use kition_kit::session::{KitError, Result, TextEdit};
use serde_json::{Value, json};

use crate::model::{SOURCE, root_id};

/// The longest anchor label, in characters.
pub const MAX_LABEL: usize = 200;
/// The longest quote, in characters.
pub const MAX_QUOTE: usize = 2_000;
/// The farthest a point may be from the page's top-left corner, in CSS pixels.
pub const MAX_POINT: f64 = 1_000_000.0;

/// The way an agent writes an anchor (the catalogue's), as a refusal says it.
pub const FORM: &str = "`anchor: {page: \"page\", point: {x, y}, label?}`, the point in CSS pixels from the page's top-left corner (as preview.click takes them), as comment.list reads it";
/// The anchor on the source, as the editor writes it for a person's selection.
pub const SOURCE_FORM: &str = "`anchor: {ids: [\"page\"], field: \"source\", range: {start, end}, quote?, label?}`, characters [start, end) of the source, as comment.list reads it";

/// Where a thread sits on a page: a point of the rendered page, or a range of its source.
pub struct PageAnchors;

fn invalid(message: impl Into<String>) -> KitError {
    KitError::new(format!("invalid-params: {}", message.into()))
}

/// A coordinate of a point: a finite number within [`MAX_POINT`] of the page's corner.
fn coordinate(value: Option<&Value>, name: &str) -> Result<f64> {
    value.and_then(Value::as_f64).filter(|number| number.is_finite() && number.abs() <= MAX_POINT).ok_or_else(|| {
        let got = value.map_or_else(|| "missing".to_owned(), Value::to_string);
        invalid(format!("`anchor.point.{name}` is {got}: a number of CSS pixels within {MAX_POINT} of the page's corner; {FORM}"))
    })
}

fn string(description: &str) -> Value {
    json!({ "type": "string", "description": description })
}

fn required(mut node: Value) -> Value {
    if let Some(object) = node.as_object_mut() {
        object.insert("required".into(), json!(true));
    }
    node
}

impl Anchors for PageAnchors {
    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "x-khp-type": "kdm.CommentAnchor",
            "additionalProperties": false,
            "description": "Where the thread is: a point of the rendered page, as comment.list reads it",
            "properties": {
                "page": required(json!({ "type": "string", "enum": [root_id().as_str()], "description": "The page: `page`, the one page of an HTML document" })),
                "point": required(json!({ "type": "object", "additionalProperties": false, "description": "CSS pixels from the page's top-left corner, as preview.click takes them", "properties": {
                    "x": required(json!({ "type": "number", "unit": "px" })),
                    "y": required(json!({ "type": "number", "unit": "px" })),
                } })),
                "label": string("A short name of the place, shown with the thread"),
            },
        })
    }

    fn notation(&self) -> String {
        "{ page: \"page\", point: { x: number, y: number }, label?: string }".to_owned()
    }

    fn check(&self, tx: &Tx<'_>, value: &Value) -> Result<CommentAnchor> {
        let Value::Object(fields) = value else {
            let got = if value.is_null() { "missing".to_owned() } else { value.to_string() };
            return Err(invalid(format!("`anchor` is {got}: {FORM}")));
        };
        if let Some(key) = fields.keys().find(|key| !matches!(key.as_str(), "page" | "point" | "ids" | "field" | "range" | "quote" | "label")) {
            return Err(invalid(format!("`anchor.{key}` is not part of an HTML anchor: {FORM}")));
        }
        let label = match fields.get("label") {
            None | Some(Value::Null) => None,
            Some(Value::String(label)) if label.chars().count() > MAX_LABEL => {
                return Err(invalid(format!("`anchor.label` is longer than {MAX_LABEL} characters")));
            }
            Some(Value::String(label)) => Some(label.clone()).filter(|label| !label.trim().is_empty()),
            Some(other) => return Err(invalid(format!("`anchor.label` is {other}: a string"))),
        };
        let quote = match fields.get("quote") {
            None | Some(Value::Null) => None,
            Some(Value::String(quote)) if quote.chars().count() > MAX_QUOTE => {
                return Err(invalid(format!("`anchor.quote` is longer than {MAX_QUOTE} characters")));
            }
            Some(Value::String(quote)) => Some(quote.clone()).filter(|quote| !quote.trim().is_empty()),
            Some(other) => return Err(invalid(format!("`anchor.quote` is {other}: a string"))),
        };
        let given = |key: &str| fields.get(key).is_some_and(|value| !value.is_null());
        if given("ids") || given("field") || given("range") {
            if given("point") || given("page") {
                return Err(invalid(format!("an anchor on the source has no `point` or `page`: {SOURCE_FORM}")));
            }
            return source_anchor(tx, fields, quote, label);
        }
        match fields.get("page") {
            Some(Value::String(page)) if page == root_id().as_str() => {}
            Some(Value::String(page)) => {
                return Err(KitError::new(format!("not-found: no page {page}; an HTML document has the one page `page`: {FORM}")));
            }
            other => {
                let got = other.map_or_else(|| "missing".to_owned(), Value::to_string);
                return Err(invalid(format!("`anchor.page` is {got}: the page's id, `page`; {FORM}")));
            }
        }
        let point = match fields.get("point") {
            Some(Value::Object(point)) => {
                if let Some(key) = point.keys().find(|key| !matches!(key.as_str(), "x" | "y")) {
                    return Err(invalid(format!("`anchor.point.{key}` is not part of a point; {FORM}")));
                }
                AnchorPoint { x: coordinate(point.get("x"), "x")?, y: coordinate(point.get("y"), "y")? }
            }
            other => {
                let got = other.map_or_else(|| "missing".to_owned(), Value::to_string);
                return Err(invalid(format!("`anchor.point` is {got}: {FORM}")));
            }
        };
        Ok(CommentAnchor { point: Some(point), page: Some(root_id().as_str().to_owned()), quote, label, ..CommentAnchor::default() })
    }
}

/// An anchor on the source: `ids: ["page"]`, `field: "source"` and a range of at least one of the
/// source's characters; its quote is the range's text when none is given.
fn source_anchor(tx: &Tx<'_>, fields: &serde_json::Map<String, Value>, quote: Option<String>, label: Option<String>) -> Result<CommentAnchor> {
    match fields.get("ids") {
        Some(Value::Array(ids)) if ids.len() == 1 && ids[0].as_str() == Some(root_id().as_str()) => {}
        other => {
            let got = other.map_or_else(|| "missing".to_owned(), Value::to_string);
            return Err(invalid(format!("`anchor.ids` is {got}: `[\"page\"]`, the page whose source it is; {SOURCE_FORM}")));
        }
    }
    match fields.get("field") {
        Some(Value::String(field)) if field == SOURCE => {}
        other => {
            let got = other.map_or_else(|| "missing".to_owned(), Value::to_string);
            return Err(invalid(format!("`anchor.field` is {got}: `source`; {SOURCE_FORM}")));
        }
    }
    let range = match fields.get("range") {
        Some(Value::Object(range)) => range,
        other => {
            let got = other.map_or_else(|| "missing".to_owned(), Value::to_string);
            return Err(invalid(format!("`anchor.range` is {got}: {{start, end}} in characters of the source; {SOURCE_FORM}")));
        }
    };
    if let Some(key) = range.keys().find(|key| !matches!(key.as_str(), "start" | "end")) {
        return Err(invalid(format!("`anchor.range.{key}` is not part of a range; {SOURCE_FORM}")));
    }
    let bound = |key: &str| range.get(key).and_then(Value::as_u64).and_then(|value| usize::try_from(value).ok());
    let (Some(start), Some(end)) = (bound("start"), bound("end")) else {
        return Err(invalid(format!("`anchor.range` needs `start` and `end`, whole numbers of characters; {SOURCE_FORM}")));
    };
    let text = tx.text(&root_id(), SOURCE)?;
    let length = text.chars().count();
    if start >= end || end > length {
        return Err(invalid(format!("`anchor.range` {start}..{end} must hold at least one of the source's {length} characters")));
    }
    let quote = quote.or_else(|| Some(text.chars().skip(start).take((end - start).min(MAX_QUOTE)).collect()));
    Ok(CommentAnchor {
        ids: vec![root_id().as_str().to_owned()],
        field: Some(SOURCE.to_owned()),
        range: Some(AnchorRange { start: start as u64, end: end as u64 }),
        quote,
        label,
        ..CommentAnchor::default()
    })
}

/// Whether a stored anchor is on the source (and not a point of the page).
fn on_source(anchor: &Value) -> bool {
    anchor.get("field").and_then(Value::as_str) == Some(SOURCE)
}

/// After the source is changed by `edits` (the characters of the source before them, in order,
/// as [`crate::model::write_source`] writes them), in the same transaction: every thread on a
/// range of the source that still holds text follows it ([`follow_range`]); a range whose text is
/// all gone stays, empty, where its text was, and the thread is `orphaned`.
pub fn follow_source(tx: &mut Tx<'_>, edits: &[TextEdit]) -> kition_kit::kdm::Result<()> {
    if edits.is_empty() {
        return Ok(());
    }
    for thread in tx.objects_of_type(kdm_comment::COMMENT_THREAD_TYPE) {
        let Ok(stored) = tx.get(&thread, "anchor") else { continue };
        if !on_source(&stored) {
            continue;
        }
        let Ok(mut anchor) = serde_json::from_value::<CommentAnchor>(stored) else { continue };
        let Some(range) = anchor.range.filter(|range| range.start < range.end) else { continue };
        let span = (usize::try_from(range.start).unwrap_or(usize::MAX), usize::try_from(range.end).unwrap_or(usize::MAX));
        let (start, end) = follow_range(edits, span);
        let next = AnchorRange { start: start as u64, end: end.max(start) as u64 };
        if next != range {
            anchor.range = Some(next);
            let value = serde_json::to_value(&anchor).map_err(|error| kition_kit::kdm::KdmError::Engine(error.to_string()))?;
            tx.set(&thread, "anchor", value)?;
        }
    }
    Ok(())
}

/// Where the characters `range` (`[start, end)`) are after `edits` (in order, each counted in
/// the characters before all of them): an edit before the range moves it, typing inside it widens
/// it, deleting in it narrows it; text typed at either end is outside it; the text that replaces
/// part of it is inside it. A range whose text is all deleted comes back empty where it was.
pub fn follow_range(edits: &[TextEdit], range: (usize, usize)) -> (usize, usize) {
    let (start, end) = range;
    // `at` in the text after the edits; `start` takes text inserted at it as after it (outside),
    // `end` as after it too (outside).
    let map = |at: usize, is_start: bool| {
        let mut shift: isize = 0;
        for edit in edits {
            let inserted = edit.insert.chars().count() as isize;
            let deleted = edit.delete;
            if edit.index + deleted < at || (deleted > 0 && edit.index + deleted == at) {
                // Wholly before `at`.
                shift += inserted - deleted as isize;
            } else if edit.index == at && deleted == 0 {
                // Typed exactly at `at`: before the range's start, after its end.
                if is_start {
                    shift += inserted;
                }
                break;
            } else if edit.index < at {
                // `at` was deleted: it goes to where the deletion was, the replacing text inside.
                let base = edit.index as isize + shift;
                return usize::try_from(if is_start { base } else { base + inserted }).unwrap_or(0);
            } else {
                break;
            }
        }
        usize::try_from(at as isize + shift).unwrap_or(0)
    };
    let (start, end) = (map(start, true), map(end, false));
    if start < end { (start, end) } else { (start.min(end), start.min(end)) }
}

/// The comment commands as the catalogue offers them: the SDK's, with the page's anchor, and
/// `comment.list` saying the page each thread shows on (`page`; `orphaned` when its anchor is not
/// on the page, KitCommon CM-C4).
pub fn commands() -> Vec<KitCommand> {
    let mut commands = comments::commands(&PageAnchors);
    for command in commands.iter_mut().filter(|command| command.id == "comment.list") {
        if let Some(members) = command
            .output_schema
            .as_mut()
            .and_then(|schema| schema.pointer_mut("/properties/threads/items/properties"))
            .and_then(Value::as_object_mut)
        {
            members.insert("page".into(), json!({ "type": "string", "description": "The page the thread shows on, `page`; absent when orphaned" }));
            members.insert("orphaned".into(), json!({ "type": "boolean", "description": "true when its anchor is not on the page" }));
        }
        command.description.push_str(" Each thread says the page it shows on (`page`); a thread whose anchor is not on the page, or whose range of the source lost all its text, is `orphaned`.");
    }
    commands
}

/// `comment.list { resolved?, author? }` → `{ threads }`, oldest first, as the SDK lists them,
/// each with the page it shows on (`page`); a thread whose anchor does not name the page, or whose
/// range of the source has lost all its text, is `orphaned`.
pub fn list(kdm_state: &KdmState, params: &Value) -> Result<Value> {
    let mut listed = comments::list(kdm_state, params)?;
    for thread in listed.get_mut("threads").and_then(Value::as_array_mut).into_iter().flatten() {
        let anchor = thread.get("anchor").cloned().unwrap_or(Value::Null);
        let on_page = if on_source(&anchor) {
            let bound = |key: &str| anchor.pointer(&format!("/range/{key}")).and_then(Value::as_u64);
            matches!((bound("start"), bound("end")), (Some(start), Some(end)) if start < end)
        } else {
            anchor.get("page").and_then(Value::as_str) == Some(root_id().as_str())
        };
        if let Some(fields) = thread.as_object_mut() {
            if on_page {
                fields.insert("page".into(), json!(root_id().as_str()));
            } else {
                fields.insert("orphaned".into(), json!(true));
            }
        }
    }
    Ok(listed)
}

/// The threads as one value, to tell whether they changed since the page was saved.
pub fn fingerprint(kdm_state: &KdmState) -> String {
    list(kdm_state, &json!({})).map(|threads| threads.to_string()).unwrap_or_default()
}
