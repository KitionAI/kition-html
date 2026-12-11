//! Comment threads on a page (KitModel M23, KitCommon CM-C) through kition-sdk's one
//! implementation of the comment commands (`kition_kit::comments`): `comment.list`, `comment.add`,
//! `comment.reply`, `comment.edit`, `comment.resolve`, `comment.move` and `comment.delete`, with the
//! ids (`thread:…`, `comment:…`), answers, author and time the SDK gives every kit. The threads are
//! the shared `CommentThread` and `Comment` objects, beside the page's source in the replica; the
//! HTML file never holds them.
//!
//! The page gives only its anchor ([`PageAnchors`]): a point of the rendered page, written as
//! `comment.list` reads it, `{ page: "page", point: { x, y }, label? }`, `point` in CSS pixels
//! from the page's top-left corner (as `preview.click` takes them).

use kition_kit::KitCommand;
use kition_kit::comments::{self, Anchors};
use kition_kit::kdm::comment::{AnchorPoint, CommentAnchor};
use kition_kit::kdm::{Replica, Tx};
use kition_kit::session::{KitError, Result};
use serde_json::{Value, json};

use crate::model::root_id;

/// The longest anchor label, in characters.
pub const MAX_LABEL: usize = 200;
/// The farthest a point may be from the page's top-left corner, in CSS pixels.
pub const MAX_POINT: f64 = 1_000_000.0;

/// The one way to write an anchor, as a refusal says it.
pub const FORM: &str = "`anchor: {page: \"page\", point: {x, y}, label?}`, the point in CSS pixels from the page's top-left corner (as preview.click takes them), as comment.list reads it";

/// Where a thread sits on a page: a point of the rendered page.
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

    fn check(&self, _tx: &Tx<'_>, value: &Value) -> Result<CommentAnchor> {
        let Value::Object(fields) = value else {
            let got = if value.is_null() { "missing".to_owned() } else { value.to_string() };
            return Err(invalid(format!("`anchor` is {got}: {FORM}")));
        };
        if let Some(key) = fields.keys().find(|key| !matches!(key.as_str(), "page" | "point" | "label")) {
            return Err(invalid(format!("`anchor.{key}` is not part of an HTML anchor: {FORM}")));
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
        let label = match fields.get("label") {
            None | Some(Value::Null) => None,
            Some(Value::String(label)) if label.chars().count() > MAX_LABEL => {
                return Err(invalid(format!("`anchor.label` is longer than {MAX_LABEL} characters")));
            }
            Some(Value::String(label)) => Some(label.clone()).filter(|label| !label.trim().is_empty()),
            Some(other) => return Err(invalid(format!("`anchor.label` is {other}: a string"))),
        };
        Ok(CommentAnchor { point: Some(point), page: Some(root_id().as_str().to_owned()), label, ..CommentAnchor::default() })
    }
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
        command.description.push_str(" Each thread says the page it shows on (`page`); a thread whose anchor is not on the page is `orphaned`.");
    }
    commands
}

/// `comment.list { resolved?, author? }` → `{ threads }`, oldest first, as the SDK lists them,
/// each with the page it shows on (`page`; a thread whose anchor does not name the page is
/// `orphaned`).
pub fn list(replica: &Replica, params: &Value) -> Result<Value> {
    let mut listed = comments::list(replica, params)?;
    for thread in listed.get_mut("threads").and_then(Value::as_array_mut).into_iter().flatten() {
        let on_page = thread.pointer("/anchor/page").and_then(Value::as_str) == Some(root_id().as_str());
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
pub fn fingerprint(replica: &Replica) -> String {
    list(replica, &json!({})).map(|threads| threads.to_string()).unwrap_or_default()
}
