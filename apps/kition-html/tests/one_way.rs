//! One way per thing: what an agent is offered is exactly what the kit takes, through the kits'
//! MCP server's tools on the `kition-html` executable, as an agent calls them.
//!
//! - The guide's start section stays within 3,500 characters, and every example in the guide runs
//!   as written: each call succeeds and answers what the guide says it answers.
//! - Written forms: each command offered lists exactly the members it takes; each listed member
//!   is taken, an unlisted one is refused.
//! - Each command and parameter `kit.json` keeps for a person (`agent.editorOnly`) is refused,
//!   naming the kept way, and is not listed; the person's editor still runs it.
//! - Read and write use one name: the source `html_inspect` reads, written back with
//!   `file.setSource`, changes nothing.
//! - On a small corpus of pages (`conformance/pages/`): two runs of two steps each with `basis`
//!   are not refused, and a page another program made saves unchanged.
//! - An agent's preview is 640 x 480, and `html_create` takes no `size`.
//! - After another program changes the page, a write with the old `basis` is refused as a
//!   conflict, and reading again and writing with the new revision works.
//! - The kit's own check is an allow-list: every command is offered to an agent or kept for a
//!   person, exactly once, and the kit refuses an agent's call of any command not offered.
//! - Concurrency protection holds by the typed id: for each kept write family, through the tools
//!   with `basis`, another writer's change of what the write reads refuses it as a conflict naming
//!   the object (`page`, `thread:…`), and a change of another object lets it apply.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::path::PathBuf;

use kition_html_kit::HtmlDocument;
use kition_kit::KitDocument;
use kition_kits::tools::{self, CallOptions, KitToolError, KitToolOutput};
use kition_kits::{KitDefinition, KitManager};
use serde_json::{Value, json};

const GUIDE: &str = include_str!("../../../agent/guide.md");
const MANIFEST: &str = include_str!("../../../kit.json");
const AGENT: &str = "agent-one-way";
/// Another writer of the same files: another agent's connection.
const OTHER: &str = "agent-other";

/// Pages written for these tests, with their CSS and scripts.
const CORPUS: &[(&str, &str)] = &[
    ("bakery-menu.html", include_str!("../../../conformance/pages/bakery-menu.html")),
    ("club-newsletter.html", include_str!("../../../conformance/pages/club-newsletter.html")),
    ("trail-status.html", include_str!("../../../conformance/pages/trail-status.html")),
    ("workshop-signup.html", include_str!("../../../conformance/pages/workshop-signup.html")),
];

/// The commands an agent is offered as run steps, both live and headless.
const OFFERED: &[&str] = &[
    "file.setSource",
    "preview.click",
    "preview.advance",
    "edit.undo",
    "edit.redo",
    "comment.list",
    "comment.add",
    "comment.reply",
    "comment.edit",
    "comment.resolve",
];

/// The engine also accepts the command the host calls on behalf of html_export.
fn engine_commands() -> BTreeSet<String> {
    names(OFFERED).into_iter().chain(["file.export".to_owned()]).collect()
}

const PAGE: &str = "<!doctype html><title>Plan</title><h1>Concert day</h1><p>Doors at seven.</p>";

fn kit() -> &'static KitDefinition {
    KitDefinition::from_manifest_text(MANIFEST).unwrap()
}

/// `agent.editorOnly`: each key with what an agent uses instead.
fn closed() -> Vec<(String, String)> {
    let manifest: Value = serde_json::from_str(MANIFEST).unwrap();
    manifest["agent"]["editorOnly"].as_object().unwrap().iter().map(|(key, instead)| (key.clone(), instead.as_str().unwrap().to_owned())).collect()
}

/// A workspace served by the kits' MCP server's tools, with the `kition-html` executable.
struct Workspace {
    kits: KitManager,
    dir: PathBuf,
}

impl Workspace {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("kition-html-one-way-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = std::fs::canonicalize(dir).unwrap();
        let kits = KitManager::new(Some(dir.clone()), vec![(kit(), Some(PathBuf::from(env!("CARGO_BIN_EXE_kition-html"))))]);
        Self { kits, dir }
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.dir.join(name), text).unwrap();
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.dir.join(name)).unwrap()
    }

    async fn call(&self, tool: &str, input: &Value) -> Result<KitToolOutput, KitToolError> {
        tools::call_as(&self.kits, tool, input, CallOptions::default(), AGENT).await.unwrap_or_else(|| panic!("{tool} is no tool"))
    }

    /// The other writer's call, which must succeed.
    async fn other(&self, tool: &str, input: Value) -> Value {
        tools::call_as(&self.kits, tool, &input, CallOptions::default(), OTHER)
            .await
            .unwrap_or_else(|| panic!("{tool} is no tool"))
            .map(|output| output.output)
            .unwrap_or_else(|error| panic!("the other writer's {tool} {input}: {}", error.structured()))
    }

    async fn ok(&self, tool: &str, input: Value) -> Value {
        self.call(tool, &input).await.map(|output| output.output).unwrap_or_else(|error| panic!("{tool} {input}: {}", error.structured()))
    }

    /// The refusal's message: the call must not run.
    async fn refused(&self, tool: &str, input: Value) -> String {
        match self.call(tool, &input).await {
            Ok(output) => panic!("{tool} {input} ran: {}", output.output),
            Err(error) => error.message,
        }
    }

    /// One `html_run` of one step as an agent: the step's answer.
    async fn step(&self, path: &str, command: &str, params: Value) -> Value {
        let ran = self.ok("html_run", json!({ "path": path, "steps": [{ "command": command, "params": params }] })).await;
        ran["completed"][0]["result"].clone()
    }

    /// The members `html_commands` lists for `command`, or `None` when it does not list it.
    async fn listed(&self, path: &str, command: &str) -> Option<Value> {
        let answer = self.ok("html_commands", json!({ "path": path, "query": command })).await;
        answer["commands"].as_array().unwrap().iter().find(|listed| listed["id"] == command).map(|listed| listed["params"].clone())
    }

    async fn close(self) {
        self.kits.shutdown().await;
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn members(schema: &Value) -> BTreeSet<String> {
    schema["properties"].as_object().map(|properties| properties.keys().cloned().collect()).unwrap_or_default()
}

fn names(list: &[&str]) -> BTreeSet<String> {
    list.iter().map(|name| (*name).to_owned()).collect()
}

fn png_size(png: &[u8]) -> (u32, u32) {
    let decoder = png::Decoder::new(std::io::Cursor::new(png));
    let reader = decoder.read_info().unwrap();
    (reader.info().width, reader.info().height)
}

// The guide.

/// The start section, trimmed.
fn start() -> &'static str {
    let from = GUIDE.find("<!-- agent-start -->").unwrap() + "<!-- agent-start -->".len();
    let to = GUIDE.find("<!-- /agent-start -->").unwrap();
    GUIDE[from..to].trim()
}

/// A call of an example in the guide: the tool, its input, and what the guide says it answers.
struct Call {
    tool: String,
    input: Value,
    answer: Option<String>,
}

/// Each `json` block of the guide: its calls, in order.
fn examples() -> Vec<Vec<Call>> {
    fn finish(text: &mut String, calls: &mut Vec<Call>) {
        let call = std::mem::take(text);
        if call.trim().is_empty() {
            return;
        }
        let (tool, input) = call.trim().split_once(' ').unwrap_or_else(|| panic!("a call is `<tool> <input>`: {call}"));
        let input = serde_json::from_str(input).unwrap_or_else(|error| panic!("{tool}'s input is JSON ({error}): {input}"));
        calls.push(Call { tool: tool.to_owned(), input, answer: None });
    }
    let mut blocks = Vec::new();
    for block in GUIDE.split("```json").skip(1) {
        let block = block.split("```").next().unwrap();
        let (mut calls, mut text) = (Vec::new(), String::new());
        for line in block.lines() {
            if let Some(answer) = line.strip_prefix("→ ") {
                finish(&mut text, &mut calls);
                calls.last_mut().unwrap_or_else(|| panic!("an answer follows a call: {line}")).answer = Some(answer.to_owned());
            } else if line.starts_with("html_") {
                finish(&mut text, &mut calls);
                text = line.to_owned();
            } else {
                text.push('\n');
                text.push_str(line);
            }
        }
        finish(&mut text, &mut calls);
        blocks.push(calls);
    }
    blocks
}

/// The diagnostics' codes, in order.
fn codes(diagnostics: &Value) -> Vec<String> {
    diagnostics.as_array().unwrap().iter().map(|diagnostic| diagnostic["code"].as_str().unwrap().to_owned()).collect()
}

#[test]
fn the_start_section_stays_within_its_budget() {
    let length = start().chars().count();
    assert!(length <= 3_500, "the start section is {length} characters");
    for said in ["file.setSource", "details.source", "basis", "640 × 480"] {
        assert!(start().contains(said), "the start section says `{said}`");
    }
    assert!(!GUIDE.contains("\"…"), "no example elides a source");
}

#[tokio::test(flavor = "multi_thread")]
async fn every_example_in_the_guide_runs_as_written() {
    let blocks = examples();
    assert!(blocks.len() >= 6, "the start example and the examples below it: {}", blocks.len());
    assert!(blocks[0].iter().any(|call| call.tool == "html_create"), "the start section's example comes first");
    for (n, calls) in blocks.iter().enumerate() {
        let ws = Workspace::new(&format!("example-{n}"));
        // A page the example reads before it writes: the source its first read answers.
        for call in calls {
            let path = call.input["path"].as_str().unwrap();
            if let Some(source) = call.answer.as_deref().and_then(|answer| answer.strip_prefix("details.source: "))
                && !ws.dir.join(path).exists()
            {
                ws.write(path, &serde_json::from_str::<String>(source).unwrap());
            }
        }
        for call in calls {
            let path = call.input["path"].as_str().unwrap();
            let got = ws.ok(&call.tool, call.input.clone()).await;
            if call.tool == "html_run" {
                for (index, step) in call.input["steps"].as_array().unwrap().iter().enumerate() {
                    let result = &got["completed"][index]["result"];
                    match step["command"].as_str().unwrap() {
                        "file.setSource" => assert_eq!(ws.read(path), step["params"]["source"].as_str().unwrap(), "example {n}: the page is saved"),
                        "preview.click" => assert_eq!(result["changed"], true, "example {n}: the click reaches the page's script: {got}"),
                        _ => {}
                    }
                }
            }
            let Some(said) = call.answer.as_deref() else { continue };
            match said.strip_prefix("details.source: ") {
                Some(source) => assert_eq!(got["details"]["source"], json!(serde_json::from_str::<String>(source).unwrap()), "example {n}"),
                None => {
                    let said: Value = serde_json::from_str(said).unwrap_or_else(|error| panic!("example {n}: the answer is JSON ({error}): {said}"));
                    assert_eq!(codes(&got["diagnostics"]), codes(&said["diagnostics"]), "example {n}: {}: {got}", call.tool);
                }
            }
        }
        ws.close().await;
    }
}

// Written forms.

#[tokio::test(flavor = "multi_thread")]
async fn the_export_tool_writes_a_decodable_movie_without_returning_its_bytes_as_a_step() {
    let ws = Workspace::new("movie");
    ws.write("Plan.html", PAGE);
    assert!(ws.listed("Plan.html", "file.export").await.is_none());
    let doc = HtmlDocument::open("Plan.html", PAGE.as_bytes()).unwrap();
    let command = doc.commands().into_iter().find(|command| command.id == "file.export").unwrap();
    let schema = command.schema.unwrap();
    assert_eq!(schema.as_object().unwrap().keys().cloned().collect::<BTreeSet<_>>(), names(&["format", "duration", "fps"]));
    assert_eq!(schema["format"]["enum"], json!(["mp4"]));
    let params = json!({"format":"mp4", "duration":500, "fps":4});
    let denied = ws.refused("html_run", json!({"path":"Plan.html", "steps":[{"command":"file.export","params":params}]})).await;
    assert!(denied.contains("html_export"), "{denied}");
    let input = json!({"path":"Plan.html","to":"Shot.mp4","options":{"duration":500,"fps":4}});
    ws.ok("html_export", input.clone()).await;
    let saved = std::fs::read(ws.dir.join("Shot.mp4")).unwrap();
    let mut clock = kition_media_playback::VideoClock::open(saved.clone().into()).unwrap();
    assert_eq!(clock.duration(), 0.5);
    for at in [0.0, 0.25] {
        let frame = clock.at(at).unwrap();
        assert!(frame.width > 0 && frame.height > 0);
        assert_eq!(frame.rgba.len(), frame.width as usize * frame.height as usize * 4);
    }
    let copy = ws.ok("html_export", input).await;
    assert_eq!(copy["files"][0]["path"], "Shot 2.mp4");
    assert_eq!(std::fs::read(ws.dir.join("Shot.mp4")).unwrap(), saved);
    let second = std::fs::read(ws.dir.join("Shot 2.mp4")).unwrap();
    assert_eq!(kition_media_playback::VideoClock::open(second.into()).unwrap().duration(), 0.5);
    for options in [json!({"colour":"red"}), json!({"duration":0}), json!({"fps":61})] {
        ws.refused("html_export", json!({"path":"Plan.html","to":"Bad.mp4","options":options})).await;
        assert!(!ws.dir.join("Bad.mp4").exists());
    }
    assert_eq!(ws.read("Plan.html"), PAGE);
    ws.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn each_command_offered_lists_exactly_the_members_it_takes() {
    // The commands the kit has, less those it keeps for a person, are the ones offered.
    let doc = HtmlDocument::open("Plan.html", PAGE.as_bytes()).unwrap();
    let kept: Vec<String> = closed().into_iter().map(|(key, _)| key).filter(|key| !key.contains('#')).collect();
    let offered: BTreeSet<String> = doc.commands().into_iter().map(|command| command.id).filter(|id| !kept.contains(id)).collect();
    assert_eq!(offered, engine_commands());

    let ws = Workspace::new("written-forms");
    ws.write("Plan.html", PAGE);
    let mut listed = std::collections::HashMap::new();
    for id in OFFERED {
        let params = ws.listed("Plan.html", id).await.unwrap_or_else(|| panic!("{id} is listed"));
        listed.insert(*id, params);
    }
    let anchor = &listed["comment.add"]["properties"]["anchor"];
    assert_eq!(members(anchor), names(&["page", "point", "label"]), "{anchor}");
    assert_eq!(members(&anchor["properties"]["point"]), names(&["x", "y"]), "{anchor}");

    // Each command with every member it lists: taken.
    let changed = PAGE.replace("seven", "eight");
    let anchor = json!({ "page": "page", "point": { "x": 12, "y": 24 }, "label": "Heading" });
    let mut written = vec![
        ("file.setSource", json!({ "source": changed })),
        ("preview.click", json!({ "x": 12, "y": 24 })),
        ("preview.advance", json!({ "duration": 16 })),
        (
            "comment.add",
            json!({ "anchor": anchor, "body": "Is the time right, @Ann?", "name": "Reviewer", "mentions": [mention("user:ann", "Ann", 19)] }),
        ),
    ];
    for (command, params) in &written {
        assert_eq!(members(&listed[command]), params.as_object().unwrap().keys().cloned().collect(), "{command} lists what it is given here");
        ws.step("Plan.html", command, params.clone()).await;
    }
    let threads = ws.step("Plan.html", "comment.list", json!({ "resolved": false, "author": "nobody" })).await;
    assert_eq!(threads["threads"], json!([]), "the filter is taken: {threads}");
    let threads = ws.step("Plan.html", "comment.list", json!({})).await;
    let thread = threads["threads"][0]["id"].as_str().unwrap().to_owned();
    let comment = threads["threads"][0]["comments"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(threads["threads"][0]["anchor"], anchor, "the anchor reads back as written");
    written = vec![
        ("comment.list", json!({ "resolved": false, "author": "nobody" })),
        (
            "comment.reply",
            json!({ "id": thread, "body": "Doors open at eight, @Ann.", "name": "Reviewer", "mentions": [mention("user:ann", "Ann", 21)] }),
        ),
        ("comment.edit", json!({ "id": comment, "body": "Is eight right, @Ann?", "mentions": [mention("user:ann", "Ann", 16)] })),
        ("comment.resolve", json!({ "id": thread, "resolved": true })),
        ("edit.undo", json!({})),
        ("edit.redo", json!({})),
    ];
    for (command, params) in &written {
        assert_eq!(members(&listed[command]), params.as_object().unwrap().keys().cloned().collect(), "{command} lists what it is given here");
        ws.step("Plan.html", command, params.clone()).await;
    }
    assert_eq!(ws.read("Plan.html"), changed, "comments are never in the file");

    // A member no command lists: refused, by name, and nothing runs.
    let before = ws.read("Plan.html");
    for (command, mut params) in [
        ("file.setSource", json!({ "source": PAGE })),
        ("preview.click", json!({ "x": 1, "y": 1 })),
        ("preview.advance", json!({ "duration": 1 })),
        ("edit.undo", json!({})),
        ("edit.redo", json!({})),
        ("comment.list", json!({})),
        ("comment.add", json!({ "anchor": { "page": "page", "point": { "x": 1, "y": 1 } }, "body": "x" })),
        ("comment.reply", json!({ "id": thread, "body": "x" })),
        ("comment.edit", json!({ "id": comment, "body": "x" })),
        ("comment.resolve", json!({ "id": thread })),
    ] {
        params["colour"] = json!("red");
        let refused = ws.refused("html_run", json!({ "path": "Plan.html", "steps": [{ "command": command, "params": params }] })).await;
        assert!(refused.contains("colour"), "{command}: {refused}");
    }
    let refused = ws
        .refused(
            "html_run",
            json!({ "path": "Plan.html", "steps": [{ "command": "comment.add", "params": { "anchor": { "page": "page", "point": { "x": 1, "y": 1 }, "colour": "red" }, "body": "x" } }] }),
        )
        .await;
    assert!(refused.contains("colour"), "{refused}");
    assert_eq!(ws.read("Plan.html"), before);
    ws.close().await;
}

// Closed commands.

/// A step that names `key` (`command` or `command#parameter`) with the thread and comment `ids`.
fn closed_step(key: &str, thread: &str, comment: &str, author: &str) -> (String, Value) {
    let anchor = json!({ "page": "page", "point": { "x": 5, "y": 5 } });
    let params = match key {
        "file.inspect" | "file.properties" | "file.render" => json!({}),
        "edit.find" => json!({ "text": "Concert" }),
        "edit.replace" => json!({ "text": "seven", "replacement": "eight", "all": true }),
        "file.setSource#base" => json!({ "source": PAGE.replace("Plan", "Plans"), "base": PAGE }),
        "edit.undo#scope" | "edit.redo#scope" => json!({ "scope": "person" }),
        "comment.move" => json!({ "id": thread, "anchor": anchor }),
        "comment.goto" | "comment.next" | "comment.previous" => json!({ "id": thread }),
        "comment.delete" => json!({ "id": thread }),
        "comment.add#author" => json!({ "anchor": anchor, "body": "Mine", "author": author }),
        "comment.add#created" => json!({ "anchor": anchor, "body": "Mine", "created": "2026-01-01T00:00:00Z" }),
        "comment.reply#author" => json!({ "id": thread, "body": "Mine", "author": author }),
        "comment.reply#created" => json!({ "id": thread, "body": "Mine", "created": "2026-01-01T00:00:00Z" }),
        "comment.edit#author" => json!({ "id": comment, "body": "Mine", "author": author }),
        other => panic!("no step for `{other}`"),
    };
    (key.split('#').next().unwrap().to_owned(), params)
}

#[tokio::test(flavor = "multi_thread")]
async fn each_command_kept_for_a_person_is_refused_naming_the_kept_way() {
    let ws = Workspace::new("closed");
    ws.write("Plan.html", PAGE);
    let navigation = ["comment.goto", "comment.next", "comment.previous"];
    let (visits, mut closed): (Vec<_>, Vec<_>) = closed().into_iter().partition(|(key, _)| navigation.contains(&key.as_str()));
    assert_eq!(closed.len(), 15, "{closed:?}");
    assert_eq!(visits.len(), 3, "{visits:?}");
    for id in navigation {
        assert!(visits.iter().any(|(key, instead)| key == id && instead.starts_with("comment.list")), "{visits:?}");
    }
    closed.extend(visits);
    assert_eq!(closed.len(), 18, "{closed:?}");
    for (key, instead) in &closed {
        let (command, params) = closed_step(key, "thread-id", "comment-id", "someone-else");
        let refused = ws.refused("html_run", json!({ "path": "Plan.html", "steps": [{ "command": command, "params": params }] })).await;
        assert!(refused.contains("is the editor's, not an agent's"), "{key}: {refused}");
        assert!(refused.contains(instead.as_str()), "{key}: the refusal names `{instead}`: {refused}");
        // Not listed: the command, or the parameter of a command an agent is offered.
        let listed = ws.listed("Plan.html", &command).await;
        match key.split_once('#') {
            None => assert!(listed.is_none(), "{key} is not listed: {listed:?}"),
            Some((_, param)) => {
                let listed = listed.unwrap_or_else(|| panic!("{command} is listed"));
                assert!(!members(&listed).contains(param), "{key} is not listed: {listed}");
            }
        }
    }
    assert_eq!(ws.read("Plan.html"), PAGE, "nothing ran");
    ws.close().await;

    // The person's editor runs each of them.
    let mut doc = HtmlDocument::open("Plan.html", PAGE.as_bytes()).unwrap();
    let added = doc.execute("comment.add", json!({ "anchor": { "page": "page", "point": { "x": 1, "y": 1 } }, "body": "First" })).unwrap();
    let thread = added["id"].as_str().unwrap().to_owned();
    let comment = doc.execute("comment.list", json!({})).unwrap()["threads"][0]["comments"][0]["id"].as_str().unwrap().to_owned();
    // The comment's deletion last: it removes the thread the others name.
    let mut keys: Vec<&String> = closed.iter().map(|(key, _)| key).collect();
    keys.sort_by_key(|key| *key == "comment.delete");
    for key in keys {
        let (command, params) = closed_step(key, &thread, &comment, "person:local");
        doc.execute(&command, params.clone()).unwrap_or_else(|error| panic!("the person runs {key} {params}: {error}"));
    }
}

// Read and write, the corpus.

#[tokio::test(flavor = "multi_thread")]
async fn the_source_read_written_back_changes_nothing() {
    let ws = Workspace::new("read-write");
    for (name, page) in CORPUS {
        ws.write(name, page);
        let read = ws.ok("html_inspect", json!({ "path": name })).await;
        let source = read["details"]["source"].as_str().unwrap_or_else(|| panic!("{name}: details.source: {read}")).to_owned();
        assert_eq!(source, *page, "{name}: the whole source is read");
        let written = ws.step(name, "file.setSource", json!({ "source": source })).await;
        assert_eq!(written["changed"], false, "{name}: {written}");
        assert_eq!(ws.read(name), *page, "{name}: the same bytes");
        let after = ws.ok("html_inspect", json!({ "path": name })).await;
        assert_eq!(after["canUndo"], false, "{name}: no undo step: {after}");
    }
    ws.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn two_runs_of_two_steps_with_basis_are_not_refused_on_the_corpus() {
    let ws = Workspace::new("basis");
    for (name, page) in CORPUS {
        ws.write(name, page);
        let read = ws.ok("html_inspect", json!({ "path": name })).await;
        let revision = read["revision"].as_str().unwrap_or_else(|| panic!("{name}: a revision: {read}")).to_owned();
        let first = page.replacen("<head>", "<head>\n<meta name=\"description\" content=\"Reviewed\">", 1);
        let ran = ws
            .ok(
                "html_run",
                json!({ "path": name, "basis": revision, "steps": [
                    { "command": "file.setSource", "params": { "source": first } },
                    { "command": "comment.add", "params": { "anchor": { "page": "page", "point": { "x": 20, "y": 20 } }, "body": "Checked the heading." } },
                ] }),
            )
            .await;
        let revision = ran["revision"].as_str().unwrap_or_else(|| panic!("{name}: a revision: {ran}")).to_owned();
        let second = first.replacen("</body>", "<p>Updated this week.</p>\n</body>", 1);
        ws.ok(
            "html_run",
            json!({ "path": name, "basis": revision, "steps": [
                { "command": "file.setSource", "params": { "source": second } },
                { "command": "preview.click", "params": { "x": 20, "y": 20 } },
            ] }),
        )
        .await;
        assert_eq!(ws.read(name), second, "{name}");
    }
    ws.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_another_program_made_saves_unchanged() {
    for (name, page) in CORPUS {
        let doc = HtmlDocument::open(name, page.as_bytes()).unwrap();
        assert_eq!(doc.save(Some(name)).unwrap(), page.as_bytes(), "{name}");
    }
    // Saved by the agent's call, with a comment: the file holds the page alone.
    let ws = Workspace::new("save-unchanged");
    for (name, page) in CORPUS {
        ws.write(name, page);
        ws.step(name, "comment.add", json!({ "anchor": { "page": "page", "point": { "x": 8, "y": 8 } }, "body": "Looks right." })).await;
        assert_eq!(ws.read(name), *page, "{name}: nothing added to the file");
        let threads = ws.step(name, "comment.list", json!({})).await;
        assert_eq!(threads["threads"].as_array().map(Vec::len), Some(1), "{name}: {threads}");
    }
    ws.close().await;
}

// The viewport.

#[tokio::test(flavor = "multi_thread")]
async fn an_agents_preview_is_640_by_480_and_create_takes_no_size() {
    let ws = Workspace::new("viewport");
    ws.ok("html_create", json!({ "path": "New.html" })).await;
    let (name, page) = CORPUS[0];
    ws.write(name, page);
    for path in ["New.html", name] {
        let seen = ws.call("html_inspect", &json!({ "path": path, "preview": true })).await.unwrap_or_else(|error| panic!("{}", error.structured()));
        let preview = seen.previews.first().unwrap_or_else(|| panic!("{path}: a preview"));
        assert_eq!(png_size(&preview.png), (640, 480), "{path}");
        assert!(seen.output["details"].get("width").is_none(), "the viewport is not read: {}", seen.output);
    }
    // `agent.createSize: false`: html_create lists no `size`, and refuses one saying why.
    let create = tools::offered(&ws.kits).into_iter().find(|tool| tool.name == "html_create").unwrap();
    assert!(create.input_schema["properties"].get("size").is_none(), "{}", create.input_schema);
    let refused = ws.refused("html_create", json!({ "path": "Wide.html", "size": { "width": 1280, "height": 720 } })).await;
    assert!(refused.contains("no size of their own") && refused.contains("size"), "{refused}");
    assert!(!ws.dir.join("Wide.html").exists());
    ws.close().await;
}

// Another program's change.

#[tokio::test(flavor = "multi_thread")]
async fn a_change_another_program_made_is_read_again_and_written_over_with_the_new_revision() {
    let ws = Workspace::new("outside");
    let (name, page) = CORPUS[2];
    ws.write(name, page);
    let mine = page.replace("Closed: fallen trees", "Open again, 5.1 km");
    let read = ws.ok("html_inspect", json!({ "path": name })).await;
    let ran = ws
        .ok(
            "html_run",
            json!({ "path": name, "basis": read["revision"], "steps": [
                { "command": "file.setSource", "params": { "source": mine } },
                { "command": "comment.add", "params": { "anchor": { "page": "page", "point": { "x": 20, "y": 20 } }, "body": "Reopened the ridge." } },
            ] }),
        )
        .await;
    // Another program changes the file the agent wrote.
    let theirs = mine.replace("Checked by the rangers this morning.", "Checked by the rangers at 7:00.");
    ws.write(name, &theirs);
    let refused = ws
        .call(
            "html_run",
            &json!({ "path": name, "basis": ran["revision"], "steps": [{ "command": "file.setSource", "params": { "source": mine } }] }),
        )
        .await;
    let refused = refused.err().unwrap_or_else(|| panic!("a write over a change not read is refused"));
    assert_eq!(refused.structured()["error"]["code"], "conflict", "{}", refused.structured());
    assert_eq!(ws.read(name), theirs, "nothing ran");
    // Read again: the other program's page, with the comment kept beside it.
    let read = ws.ok("html_inspect", json!({ "path": name })).await;
    assert_eq!(read["details"]["source"], json!(theirs), "{read}");
    let threads = ws.step(name, "comment.list", json!({})).await;
    assert_eq!(threads["threads"].as_array().map(Vec::len), Some(1), "{threads}");
    let read = ws.ok("html_inspect", json!({ "path": name })).await;
    let both = theirs.replace("Fire tower climb", "Fire tower climb (stairs repaired)");
    ws.ok("html_run", json!({ "path": name, "basis": read["revision"], "steps": [{ "command": "file.setSource", "params": { "source": both } }] }))
        .await;
    assert_eq!(ws.read(name), both);
    ws.close().await;
}

// The kit's own check.

/// Section 4 of the standard: the kit's agent check is an allow-list. Every command of the
/// catalogue is offered to an agent (`AGENT_COMMANDS`) or kept for a person (`agent.editorOnly`),
/// exactly once, and the kit itself refuses an agent's call of any other command before it runs,
/// naming the kept way, so a command new to the kit is a person's until it is listed.
#[test]
fn every_command_is_offered_to_an_agent_or_kept_for_a_person_exactly_once() {
    use kition_kit::kdm::Origin;
    use kition_kit::session::KitSessionDocument;

    let offered = names(kition_html_kit::AGENT_COMMANDS);
    assert_eq!(offered, engine_commands());
    let kept: BTreeSet<String> = closed().into_iter().map(|(key, _)| key).filter(|key| !key.contains('#')).collect();
    let mut doc = HtmlDocument::open("Plan.html", PAGE.as_bytes()).unwrap();
    let all: BTreeSet<String> = doc.commands().into_iter().map(|command| command.id).collect();
    for id in &all {
        let lists = [offered.contains(id), kept.contains(id)];
        assert_eq!(lists.iter().filter(|listed| **listed).count(), 1, "{id}: offered to an agent, kept for a person: {lists:?}");
    }
    for listed in offered.iter().chain(&kept) {
        assert!(all.contains(listed), "{listed} is no command of the kit");
    }

    let agent = Origin::agent("agent:test");
    for (key, instead) in closed().iter().filter(|(key, _)| !key.contains('#')) {
        let (command, params) = closed_step(key, "thread:x", "comment:x", "agent:test");
        let refused = doc.execute_as(&command, params, &agent).unwrap_err();
        assert!(refused.contains("is the editor's, not an agent's") && refused.contains(instead.as_str()), "{key}: {refused}");
    }
    let refused = doc.execute_as("preview.notInTheKit", json!({}), &agent).unwrap_err();
    assert!(refused.contains("not offered to agents"), "{refused}");
    assert_eq!(doc.source(), PAGE, "nothing ran");
    assert!(doc.execute("comment.list", json!({})).unwrap()["threads"].as_array().is_some_and(Vec::is_empty));
}

// Concurrency protection by the typed id.

/// The ids a refused write's conflicts name; the refusal must be a conflict.
fn conflicts(error: &KitToolError) -> Vec<String> {
    let refused = error.structured();
    assert_eq!(refused["error"]["code"], "conflict", "{refused}");
    refused["conflicts"]
        .as_array()
        .unwrap_or_else(|| panic!("conflicts: {refused}"))
        .iter()
        .map(|c| c["id"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// The thread `id` as `comment.list` reads it.
async fn thread(ws: &Workspace, path: &str, id: &str) -> Value {
    let threads = ws.step(path, "comment.list", json!({})).await;
    threads["threads"].as_array().unwrap().iter().find(|thread| thread["id"] == id).cloned().unwrap_or_else(|| panic!("no {id}: {threads}"))
}

/// The bodies of the thread `id`'s comments, in order.
async fn bodies(ws: &Workspace, path: &str, id: &str) -> Vec<String> {
    thread(ws, path, id).await["comments"].as_array().unwrap().iter().map(|comment| comment["body"].as_str().unwrap().to_owned()).collect()
}

/// For each kept write family, through the real tools with `basis`: another writer's change of
/// what the write reads refuses it as a conflict that names the object by the id the tools use
/// (`page` for the page's source, `thread:…` for a thread), nothing of it written; another
/// writer's change of another object lets it apply, and both changes are kept. `comment.add`
/// makes a new thread and reads no object another writer can change, so it applies beside
/// another writer's change of the source and of another thread. The comment
/// commands are one handler (kition-sdk's `comments::write`, ids typed by the schema's tool ids):
/// `comment.reply` and `comment.resolve` on a thread another writer resolved or reopened, and
/// `comment.edit`, whose comment no other writer may change, beside a change of another thread.
/// `preview.click` and `preview.advance` store nothing; `edit.undo` and `edit.redo` take back the
/// caller's own steps.
#[tokio::test(flavor = "multi_thread")]
async fn every_kept_write_family_holds_what_it_reads_by_the_typed_id() {
    let ws = Workspace::new("guard");
    let revision = |read: &Value| read["revision"].as_str().unwrap_or_else(|| panic!("a revision: {read}")).to_owned();
    let anchor = json!({ "page": "page", "point": { "x": 20, "y": 20 } });

    // file.setSource: the page's source.
    let path = "Source.html";
    ws.write(path, PAGE);
    let basis = revision(&ws.ok("html_inspect", json!({ "path": path })).await);
    let theirs = PAGE.replace("Concert day", "Concert night");
    ws.other("html_run", json!({ "path": path, "steps": [{ "command": "file.setSource", "params": { "source": theirs } }] })).await;
    let mine = PAGE.replace("seven", "eight");
    let refused =
        ws.call("html_run", &json!({ "path": path, "basis": basis, "steps": [{ "command": "file.setSource", "params": { "source": mine } }] })).await;
    let named = conflicts(&refused.err().unwrap_or_else(|| panic!("file.setSource over another writer's source is refused")));
    assert!(named.iter().any(|id| id == "page"), "the page: {named:?}");
    assert_eq!(ws.read(path), theirs, "nothing written");
    let basis = revision(&ws.ok("html_inspect", json!({ "path": path })).await);
    let added = ws
        .other("html_run", json!({ "path": path, "steps": [{ "command": "comment.add", "params": { "anchor": anchor, "body": "Theirs" } }] }))
        .await;
    let their_thread = added["completed"][0]["result"]["id"].as_str().unwrap().to_owned();
    let mine = theirs.replace("seven", "eight");
    ws.ok("html_run", json!({ "path": path, "basis": basis, "steps": [{ "command": "file.setSource", "params": { "source": mine } }] })).await;
    assert_eq!(ws.read(path), mine, "the write applies beside another writer's thread");
    assert_eq!(bodies(&ws, path, &their_thread).await, ["Theirs"], "and the thread is kept");

    // comment.add: a new thread reads no object others can change (the page is fixed, `page`), so
    // another writer's change of the source or of another thread lets it apply, both kept.
    let basis = revision(&ws.ok("html_inspect", json!({ "path": path })).await);
    let theirs = mine.replace("Doors", "Gates");
    ws.other("html_run", json!({ "path": path, "steps": [{ "command": "file.setSource", "params": { "source": theirs } }] })).await;
    ws.other(
        "html_run",
        json!({ "path": path, "steps": [{ "command": "comment.reply", "params": { "id": their_thread, "body": "Theirs again" } }] }),
    )
    .await;
    let ran = ws
        .ok(
            "html_run",
            json!({ "path": path, "basis": basis, "steps": [{ "command": "comment.add", "params": { "anchor": anchor, "body": "Mine" } }] }),
        )
        .await;
    let my_thread = ran["completed"][0]["result"]["id"].as_str().unwrap().to_owned();
    assert!(my_thread.starts_with("thread:"), "{ran}");
    assert_eq!(bodies(&ws, path, &my_thread).await, ["Mine"]);
    assert_eq!(bodies(&ws, path, &their_thread).await, ["Theirs", "Theirs again"]);
    assert_eq!(ws.read(path), theirs, "their source is kept");

    // comment.reply and comment.resolve: the thread they name. Another writer resolves or reopens
    // it (its `resolved`); a reply of theirs is a new comment, which never refuses a write.
    for (command, params, their_resolved) in [
        ("comment.reply", json!({ "id": my_thread, "body": "Done." }), true),
        ("comment.resolve", json!({ "id": my_thread, "resolved": true }), false),
    ] {
        let basis = revision(&ws.ok("html_inspect", json!({ "path": path })).await);
        ws.other(
            "html_run",
            json!({ "path": path, "steps": [{ "command": "comment.resolve", "params": { "id": my_thread, "resolved": their_resolved } }] }),
        )
        .await;
        let before = thread(&ws, path, &my_thread).await;
        let refused = ws.call("html_run", &json!({ "path": path, "basis": basis, "steps": [{ "command": command, "params": params }] })).await;
        let named = conflicts(&refused.err().unwrap_or_else(|| panic!("{command} on a thread another writer changed is refused")));
        assert!(named.contains(&my_thread), "{command}: the thread by its typed id {my_thread}: {named:?}");
        assert_eq!(thread(&ws, path, &my_thread).await, before, "{command}: nothing written");
        let basis = revision(&ws.ok("html_inspect", json!({ "path": path })).await);
        ws.other("html_run", json!({ "path": path, "steps": [{ "command": "comment.reply", "params": { "id": their_thread, "body": command } }] }))
            .await;
        ws.ok("html_run", json!({ "path": path, "basis": basis, "steps": [{ "command": command, "params": params }] })).await;
        assert_eq!(bodies(&ws, path, &their_thread).await.last().map(String::as_str), Some(command), "{command}: theirs is kept");
    }
    let mine_now = thread(&ws, path, &my_thread).await;
    assert_eq!(mine_now["resolved"], true);
    assert!(mine_now["comments"].as_array().unwrap().iter().any(|comment| comment["body"] == "Done."), "{mine_now}");

    // comment.edit: the comment it names, by its typed id, beside another writer's change.
    let comment = mine_now["comments"][0]["id"].as_str().unwrap().to_owned();
    assert!(comment.starts_with("comment:"), "{mine_now}");
    let basis = revision(&ws.ok("html_inspect", json!({ "path": path })).await);
    ws.other("html_run", json!({ "path": path, "steps": [{ "command": "comment.resolve", "params": { "id": their_thread } }] })).await;
    ws.ok(
        "html_run",
        json!({ "path": path, "basis": basis, "steps": [{ "command": "comment.edit", "params": { "id": comment, "body": "Mine, edited" } }] }),
    )
    .await;
    assert_eq!(bodies(&ws, path, &my_thread).await[0], "Mine, edited");
    assert_eq!(thread(&ws, path, &their_thread).await["resolved"], true, "theirs is kept");
    assert_eq!(ws.read(path), theirs, "comments are never in the file");
    ws.close().await;
}

// The agent's face through the person's editor.

/// An agent working through the open editor (`ai/commands`, `ai/inspect`: the page's
/// `agentCommands()` and `agentInspect()`) is offered what the headless kit offers it: the
/// commands `html_commands` lists, each as the catalogue declares it, none kept for a person, and
/// the details `html_inspect` reads, without the person's viewport. The editor's own `commands()`
/// and `inspect()` keep the person's.
#[tokio::test(flavor = "multi_thread")]
async fn the_editor_offers_an_agent_the_commands_and_reads_of_the_headless_kit() {
    let doc = HtmlDocument::open("Plan.html", PAGE.as_bytes()).unwrap();
    let offered: BTreeSet<String> = doc.agent_commands().into_iter().map(|command| command.id).collect();
    assert_eq!(offered, names(OFFERED));
    let person = doc.commands();
    for command in doc.agent_commands() {
        let theirs = person.iter().find(|candidate| candidate.id == command.id).unwrap();
        assert_eq!(command.schema, theirs.schema, "{}", command.id);
    }
    for (key, _) in closed().iter().filter(|(key, _)| !key.contains('#')) {
        assert!(!offered.contains(key), "{key} is offered to an agent through the editor");
        assert!(person.iter().any(|command| &command.id == key), "{key} left the person's catalogue");
    }

    let ws = Workspace::new("editor-face");
    ws.write("Plan.html", PAGE);
    let headless: BTreeSet<String> = ws.ok("html_commands", json!({ "path": "Plan.html" })).await["commands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|listed| listed["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(offered, headless, "the editor and html_commands offer one list");
    let read = ws.ok("html_inspect", json!({ "path": "Plan.html" })).await;
    let face = doc.agent_inspect().unwrap();
    for key in kition_html_kit::EDITOR_STATE {
        assert!(face.get(key).is_none(), "the agent reads the person's viewport `{key}`: {face}");
        assert!(read["details"].get(key).is_none(), "html_inspect reads `{key}`: {read}");
        assert!(doc.inspect().unwrap().get(key).is_some(), "the editor keeps `{key}`");
    }
    for (key, value) in face.as_object().unwrap() {
        assert_eq!(read["details"].get(key), Some(value), "`{key}`: the editor's agent face and html_inspect differ: {read}");
    }
    ws.close().await;
}

/// A mention of `name` at `start` of a comment's body: `@` and the name, in UTF-16 units.
fn mention(person: &str, name: &str, start: usize) -> Value {
    json!({ "person": person, "name": name, "start": start, "length": name.encode_utf16().count() + 1 })
}
