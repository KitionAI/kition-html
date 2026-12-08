//! Comment threads on a page (KitModel M23, KitCommon CM-C): the shared `CommentThread` and
//! `Comment` objects of `kition_kit::kdm::comment`, beside the page's source in the replica. The
//! HTML file never holds them: a thread points at the page, and nothing in the source points back.
//!
//! An HTML anchor is KitCommon's anchor (CM-C3) at a point of the rendered page:
//! `{ page: "page", point: { x, y }, label? }`, `point` in CSS pixels from the page's top-left
//! corner (as `preview.click` takes them). `page` may be left out; it is always the page.
//!
//! Every write is one transaction of the session: one undo step of whoever wrote it. A comment is
//! written as its caller ([`Caller`]); only its author changes its text.

use kition_kit::kdm::comment::{self, AnchorPoint, CommentAnchor, NewComment};
use kition_kit::kdm::{ObjectId, Replica, Tx};
use kition_kit::session::{KitError, Result};
use serde_json::{Value, json};

use crate::model::root_id;

/// The longest comment, in characters.
pub const MAX_BODY: usize = 10_000;
/// The longest anchor label and display name, in characters.
pub const MAX_LABEL: usize = 200;
/// The farthest a point may be from the page's top-left corner, in CSS pixels.
pub const MAX_POINT: f64 = 1_000_000.0;

/// The commands that write only comment threads (`kit.json` `collaboration.comments.commands`).
pub const WRITES: &[&str] = &["comment.add", "comment.reply", "comment.edit", "comment.resolve", "comment.move", "comment.delete"];

/// Who runs a comment command and when.
pub struct Caller<'a> {
    /// The caller's principal: a comment is written as them.
    pub principal: &'a str,
    /// The page's own person, whose principal the host knows and passes as `author`.
    pub local: bool,
    /// Now, ISO 8601 UTC, for a comment written without `created`.
    pub now: &'a str,
}

fn invalid(message: impl Into<String>) -> KitError {
    KitError::new(format!("invalid-params: {}", message.into()))
}

fn not_found(message: impl Into<String>) -> KitError {
    KitError::new(format!("not-found: {}", message.into()))
}

fn text<'a>(params: &'a Value, key: &str) -> Result<Option<&'a str>> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.as_str())),
        Some(_) => Err(invalid(format!("`{key}` must be a string"))),
    }
}

/// Runs comment command `id` (one of [`WRITES`]) in the transaction.
pub fn write(tx: &mut Tx<'_>, id: &str, params: &Value, caller: &Caller<'_>) -> Result<Value> {
    if !params.is_object() {
        return Err(invalid("params must be an object"));
    }
    let failed = |error: kition_kit::kdm::KdmError| invalid(error.to_string());
    match id {
        "comment.add" => {
            let anchor = anchor(params.get("anchor"))?;
            let comment = new_comment(params, caller)?;
            let (thread, first) = comment::add_thread(tx, &anchor, &comment).map_err(failed)?;
            Ok(json!({ "thread": thread.as_str(), "comment": first.as_str() }))
        }
        "comment.reply" => {
            let thread = thread(tx, params)?;
            let comment = new_comment(params, caller)?;
            let id = comment::reply(tx, &thread, &comment).map_err(failed)?;
            Ok(json!({ "thread": thread.as_str(), "comment": id.as_str() }))
        }
        "comment.edit" => {
            let thread = thread(tx, params)?;
            let comment = own_comment(tx, &thread, params)?;
            let body = body(params)?;
            let who = author(params, caller)?;
            let written = tx.get(&comment, "author").ok().and_then(|value| value.as_str().map(str::to_owned)).unwrap_or_default();
            if written != who {
                return Err(invalid(format!("the comment is {written:?}'s; only its author changes it")));
            }
            let length = tx.text_len(&comment, "body")?;
            if length > 0 {
                tx.text_delete(&comment, "body", 0, length)?;
            }
            tx.text_insert(&comment, "body", 0, &body)?;
            Ok(json!({ "thread": thread.as_str(), "comment": comment.as_str() }))
        }
        "comment.resolve" => {
            let thread = thread(tx, params)?;
            let resolved = match params.get("resolved") {
                None | Some(Value::Null) => true,
                Some(Value::Bool(flag)) => *flag,
                Some(_) => return Err(invalid("`resolved` must be true or false")),
            };
            comment::set_resolved(tx, &thread, resolved).map_err(failed)?;
            Ok(json!({ "thread": thread.as_str(), "resolved": resolved }))
        }
        "comment.move" => {
            let thread = thread(tx, params)?;
            let anchor = anchor(params.get("anchor"))?;
            tx.set(&thread, "anchor", serde_json::to_value(&anchor).map_err(|error| invalid(error.to_string()))?)?;
            Ok(json!({ "thread": thread.as_str() }))
        }
        "comment.delete" => {
            let thread = thread(tx, params)?;
            match text(params, "comment")? {
                Some(_) => {
                    let comment = own_comment(tx, &thread, params)?;
                    comment::delete_comment(tx, &thread, &comment).map_err(failed)?;
                }
                None => comment::delete_thread(tx, &thread).map_err(failed)?,
            }
            Ok(json!({ "thread": thread.as_str() }))
        }
        other => Err(invalid(format!("{other} is not a comment command"))),
    }
}

/// `comment.list { resolved?, author? }` → `{ threads }`: each thread with its anchor as written,
/// its comments in order, and the page it shows on (`page`; a thread whose anchor does not name
/// the page is `orphaned`).
pub fn list(replica: &Replica, params: &Value) -> Result<Value> {
    let resolved = match params.get("resolved") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(flag)) => Some(*flag),
        Some(_) => return Err(invalid("`resolved` must be true or false")),
    };
    let author = text(params, "author")?;
    let threads = comment::threads(replica)?;
    let listed: Vec<Value> = threads
        .iter()
        .filter(|thread| resolved.is_none_or(|wanted| thread.resolved == wanted))
        .filter(|thread| author.is_none_or(|author| thread.comments.iter().any(|comment| comment.author == author)))
        .map(|thread| {
            let comments: Vec<Value> = thread
                .comments
                .iter()
                .map(|comment| {
                    let mut out = json!({ "id": comment.id.as_str(), "author": comment.author, "body": comment.body });
                    if let Some(fields) = out.as_object_mut() {
                        if let Some(name) = &comment.name {
                            fields.insert("name".into(), json!(name));
                        }
                        // A comment whose time is not known has no `created` (left out, not null).
                        if let Some(created) = &comment.created {
                            fields.insert("created".into(), json!(created));
                        }
                    }
                    out
                })
                .collect();
            let mut out = json!({ "id": thread.id.as_str(), "anchor": thread.anchor, "resolved": thread.resolved, "comments": comments });
            if let Some(fields) = out.as_object_mut() {
                match thread.anchor().filter(|anchor| anchor.page.as_deref() == Some(root_id().as_str())) {
                    Some(_) => fields.insert("page".into(), json!(root_id().as_str())),
                    None => fields.insert("orphaned".into(), json!(true)),
                };
            }
            out
        })
        .collect();
    Ok(json!({ "threads": listed }))
}

/// The threads as one value, to tell whether they changed since the page was saved.
pub fn fingerprint(replica: &Replica) -> String {
    list(replica, &json!({})).map(|threads| threads.to_string()).unwrap_or_default()
}

/// The thread `id` names: a `CommentThread` of the page.
fn thread(tx: &Tx<'_>, params: &Value) -> Result<ObjectId> {
    let id = ObjectId::from_string(text(params, "id")?.ok_or_else(|| invalid("`id` must be a comment thread's id"))?);
    if !tx.exists(&id) || tx.object_type(&id).ok().as_deref() != Some(comment::COMMENT_THREAD_TYPE) {
        return Err(not_found(format!("no comment thread {}", id.as_str())));
    }
    Ok(id)
}

/// The comment `comment` names, one of `thread`'s.
fn own_comment(tx: &Tx<'_>, thread: &ObjectId, params: &Value) -> Result<ObjectId> {
    let id = ObjectId::from_string(text(params, "comment")?.ok_or_else(|| invalid("`comment` must be a comment's id"))?);
    if !tx.exists(&id) || !tx.list_items(thread, "comments")?.contains(&id) {
        return Err(not_found(format!("no comment {} in thread {}", id.as_str(), thread.as_str())));
    }
    Ok(id)
}

/// A comment's text: not blank, at most [`MAX_BODY`] characters.
fn body(params: &Value) -> Result<String> {
    let body = text(params, "body")?.ok_or_else(|| invalid("`body` must be the comment's text"))?;
    if body.trim().is_empty() {
        return Err(invalid("`body` is empty"));
    }
    if body.chars().count() > MAX_BODY {
        return Err(invalid(format!("`body` is longer than {MAX_BODY} characters")));
    }
    Ok(body.to_owned())
}

/// Whom a comment is written as: the caller. The page's own person names themselves (`author`,
/// the principal the host knows them by); any other caller cannot write as someone else.
fn author(params: &Value, caller: &Caller<'_>) -> Result<String> {
    match text(params, "author")? {
        Some(author) if caller.local || author == caller.principal => Ok(author.to_owned()),
        Some(author) => Err(invalid(format!("author {author:?} is not the caller ({}); a comment is written as its caller", caller.principal))),
        None => Ok(caller.principal.to_owned()),
    }
}

fn new_comment(params: &Value, caller: &Caller<'_>) -> Result<NewComment> {
    let body = body(params)?;
    let author = author(params, caller)?;
    let name = match text(params, "name")? {
        Some(name) if name.chars().count() > MAX_LABEL => return Err(invalid(format!("`name` is longer than {MAX_LABEL} characters"))),
        Some(name) if !name.trim().is_empty() => Some(name.to_owned()),
        _ => None,
    };
    let created = Some(text(params, "created")?.unwrap_or(caller.now).to_owned());
    Ok(NewComment { author, name, body, created })
}

/// A coordinate of a point: a finite number within [`MAX_POINT`] of the page's corner.
fn coordinate(value: Option<&Value>, name: &str) -> Result<f64> {
    value.and_then(Value::as_f64).filter(|number| number.is_finite() && number.abs() <= MAX_POINT).ok_or_else(|| {
        let got = value.map_or_else(|| "missing".to_owned(), Value::to_string);
        invalid(format!("`anchor.point.{name}` is {got}: a number of CSS pixels within {MAX_POINT} of the page's corner"))
    })
}

/// An HTML anchor (see the module): the page, a point on it, and a label.
pub fn anchor(value: Option<&Value>) -> Result<CommentAnchor> {
    let Some(Value::Object(fields)) = value else {
        return Err(invalid("`anchor` must be { page?, point, label? }"));
    };
    for key in fields.keys() {
        if !matches!(key.as_str(), "page" | "point" | "label") {
            return Err(invalid(format!("`anchor.{key}` is not part of an HTML anchor (page, point, label)")));
        }
    }
    match fields.get("page") {
        None | Some(Value::Null) => {}
        Some(Value::String(page)) if page == root_id().as_str() => {}
        Some(Value::String(page)) => return Err(not_found(format!("no page {page}; an HTML document has the one page `page`"))),
        Some(_) => return Err(invalid("`anchor.page` must be the page's id, `page`")),
    }
    let point = match fields.get("point") {
        Some(Value::Object(point)) => {
            if let Some(key) = point.keys().find(|key| !matches!(key.as_str(), "x" | "y")) {
                return Err(invalid(format!("`anchor.point.{key}` is not part of a point; write {{ x, y }}")));
            }
            AnchorPoint { x: coordinate(point.get("x"), "x")?, y: coordinate(point.get("y"), "y")? }
        }
        other => {
            let got = other.map_or_else(|| "missing".to_owned(), Value::to_string);
            return Err(invalid(format!("`anchor.point` is {got}: write {{ x, y }} in CSS pixels from the page's top-left corner")));
        }
    };
    let label = match fields.get("label") {
        None | Some(Value::Null) => None,
        Some(Value::String(label)) if label.chars().count() > MAX_LABEL => {
            return Err(invalid(format!("`anchor.label` is longer than {MAX_LABEL} characters")));
        }
        Some(Value::String(label)) => Some(label.clone()).filter(|label| !label.trim().is_empty()),
        Some(_) => return Err(invalid("`anchor.label` must be a string")),
    };
    Ok(CommentAnchor { point: Some(point), page: Some(root_id().as_str().to_owned()), label, ..CommentAnchor::default() })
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

/// An HTML anchor's schema: a point on the page.
fn anchor_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "description": "Where the thread is: a point of the rendered page",
        "properties": {
            "page": string("The page: `page`, the one page of an HTML document (the default)"),
            "point": required(json!({ "type": "object", "additionalProperties": false, "description": "CSS pixels from the page's top-left corner, as preview.click takes them", "properties": {
                "x": required(json!({ "type": "number", "unit": "px" })),
                "y": required(json!({ "type": "number", "unit": "px" })),
            } })),
            "label": string("A short name of the place, shown with the thread"),
        },
    })
}

/// The comment commands as the catalogue offers them: what each does, its parameters and its answer.
pub fn commands() -> Vec<kition_kit::KitCommand> {
    let thread = || required(string("The thread's id, as comment.list answers it"));
    let author = || string("The principal writing it: the caller (by default)");
    let rows: [(&str, &str, &str, &str, Value); 7] = [
        (
            "comment.list",
            "List comment threads",
            "Lists the page's comment threads with their comments, resolved state, anchor and the page each shows on; a thread whose anchor is not on the page is `orphaned`. Use it to get the thread ids the other comment commands take. Changes nothing.",
            "{ resolved?: boolean, author?: string }",
            json!({
                "resolved": { "type": "boolean", "description": "Only resolved threads (true) or only open ones (false)" },
                "author": string("Only threads with a comment by this principal"),
            }),
        ),
        (
            "comment.add",
            "Add a comment",
            "Starts a comment thread at a point of the rendered page and answers the thread's and the comment's ids. Comments are kept with the page's history, never in the HTML file.",
            "{ anchor: { page?: string, point: { x: number, y: number }, label?: string }, body: string, author?: string, name?: string, created?: string }",
            json!({
                "anchor": required(anchor_schema()),
                "body": required(string("The comment's text")),
                "author": author(),
                "name": string("The author's display name"),
                "created": string("When it was written, ISO 8601 UTC (now by default)"),
            }),
        ),
        (
            "comment.reply",
            "Reply to a comment",
            "Adds a reply to the comment thread `id` and answers the new comment's id.",
            "{ id: string, body: string, author?: string, name?: string, created?: string }",
            json!({
                "id": thread(),
                "body": required(string("The reply's text")),
                "author": author(),
                "name": string("The author's display name"),
                "created": string("When it was written, ISO 8601 UTC (now by default)"),
            }),
        ),
        (
            "comment.edit",
            "Edit a comment",
            "Changes the text of the comment `comment` of the thread `id`; a comment is changed by its author only.",
            "{ id: string, comment: string, body: string, author?: string }",
            json!({
                "id": thread(),
                "comment": required(string("The comment's id")),
                "body": required(string("The comment's new text")),
                "author": author(),
            }),
        ),
        (
            "comment.resolve",
            "Resolve a comment thread",
            "Marks the comment thread `id` resolved, or open again with `resolved: false`.",
            "{ id: string, resolved?: boolean }",
            json!({
                "id": thread(),
                "resolved": { "type": "boolean", "description": "false opens the thread again (true by default)" },
            }),
        ),
        (
            "comment.move",
            "Move a comment thread",
            "Anchors the comment thread `id` to another point of the page.",
            "{ id: string, anchor: { page?: string, point: { x: number, y: number }, label?: string } }",
            json!({ "id": thread(), "anchor": required(anchor_schema()) }),
        ),
        (
            "comment.delete",
            "Delete a comment",
            "Deletes the comment `comment` of the thread `id` (deleting its last one removes the thread), or the whole thread without `comment`.",
            "{ id: string, comment?: string }",
            json!({ "id": thread(), "comment": string("The comment's id; the whole thread without it") }),
        ),
    ];
    rows.into_iter()
        .map(|(id, title, description, params, schema)| kition_kit::KitCommand {
            id: id.into(),
            title: title.into(),
            description: description.into(),
            output_schema: output_schema(id),
            mutates: id != "comment.list",
            enabled: true,
            params: Some(params.into()),
            schema: Some(schema),
            ..Default::default()
        })
        .collect()
}

/// What a comment command answers.
fn output_schema(id: &str) -> Option<Value> {
    let comment = json!({ "type": "object", "additionalProperties": false, "properties": {
        "id": { "type": "string", "required": true },
        "author": { "type": "string", "required": true, "description": "The principal who wrote it" },
        "name": { "type": "string", "description": "Their display name then" },
        "body": { "type": "string", "required": true },
        "created": { "type": "string", "description": "When it was written, ISO 8601 UTC; left out when not known" },
    } });
    match id {
        "comment.list" => Some(json!({ "type": "object", "additionalProperties": false, "properties": {
            "threads": { "type": "array", "required": true, "description": "The threads, oldest first", "items": { "type": "object", "additionalProperties": false, "properties": {
                "id": { "type": "string", "required": true, "description": "The thread's id: what the other comment commands take" },
                "anchor": { "type": "json", "required": true, "description": "Where it is: { page, point, label? }" },
                "resolved": { "type": "boolean", "required": true },
                "page": { "type": "string", "description": "The page the thread shows on; absent when orphaned" },
                "orphaned": { "type": "boolean", "description": "true when its anchor is not on the page" },
                "comments": { "type": "array", "required": true, "description": "Its comments in order; the first opened it", "items": comment },
            } } },
        } })),
        "comment.add" | "comment.reply" | "comment.edit" => Some(json!({ "type": "object", "additionalProperties": false, "properties": {
            "thread": { "type": "string", "required": true }, "comment": { "type": "string", "required": true },
        } })),
        "comment.resolve" => Some(json!({ "type": "object", "additionalProperties": false, "properties": {
            "thread": { "type": "string", "required": true }, "resolved": { "type": "boolean", "required": true },
        } })),
        _ => Some(json!({ "type": "object", "additionalProperties": false, "properties": { "thread": { "type": "string", "required": true } } })),
    }
}
