//! The agent's drafts without an open editor (KHP A12 to A15; kition-kits `drafts.rs`, the path
//! `kition mcp` and `kition gateway` take): `kit.json` declares `agent.drafts`, so the kit offers
//! the draft tools, and the `kition-html` executable holds the draft over the Kit Process
//! Protocol. The draft forks from the page's KDM state (`model.export`, then `model.open`), takes
//! the agent's commands while the file stays as it was, is compared field by field
//! (`model.describe`) with both sides drawn, and is merged (`model.save` of the draft) or
//! discarded; a draft whose file changed since it forked is not merged over that change.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use kition_kits::tools::{self, CallOptions};
use kition_kits::{KitDefinition, KitManager, drafts};
use serde_json::{Value, json};

const ME: &str = "agent-me";
const FILE: &str = "Plan.html";
const PAGE: &str = "<!doctype html><title>Plan</title><h1>Concert day</h1><p>Doors at seven.</p>";
const DRAFTED: &str = "<!doctype html><title>Plan</title><h1>Concert day</h1><p>Doors at eight.</p>";

fn kit() -> &'static KitDefinition {
    KitDefinition::from_manifest_text(include_str!("../../../kit.json")).unwrap()
}

struct Drafts {
    kits: KitManager,
    workspace: PathBuf,
}

impl Drafts {
    fn new() -> Self {
        let workspace = std::env::temp_dir().join(format!("kition-html-drafts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&workspace);
        std::fs::create_dir_all(&workspace).unwrap();
        let workspace = std::fs::canonicalize(workspace).unwrap();
        std::fs::write(workspace.join(FILE), PAGE).unwrap();
        let kits =
            KitManager::new(Some(workspace.clone()), vec![(kit(), Some(PathBuf::from(env!("CARGO_BIN_EXE_kition-html"))))]).with_headless_drafts();
        Self { kits, workspace }
    }

    fn file(&self) -> String {
        std::fs::read_to_string(self.workspace.join(FILE)).unwrap()
    }

    async fn ok(&self, action: &str, mut input: Value) -> Value {
        input["path"] = json!(FILE);
        match tools::call_as(&self.kits, &format!("html_{action}"), &input, CallOptions::default(), ME).await {
            Some(Ok(output)) => output.output,
            Some(Err(error)) => panic!("html_{action}: {}", error.structured()),
            None => panic!("html_{action} is no tool"),
        }
    }

    /// Replaces the page's source in the agent's draft.
    async fn set_in_draft(&self, source: &str) -> Value {
        self.ok("run", json!({ "draft": true, "steps": [{ "command": "file.setSource", "params": { "source": source } }] })).await
    }

    /// The source `html_inspect` reads, of the draft or of the file.
    async fn source(&self, draft: bool) -> String {
        let seen = self.ok("inspect", json!({ "draft": draft })).await;
        seen["details"]["source"].as_str().unwrap_or_else(|| panic!("a source: {seen}")).to_owned()
    }

    async fn compare(&self) -> Value {
        drafts::compare(&self.kits, FILE, true).await.unwrap_or_else(|error| panic!("compare: {}", error.message))
    }
}

#[test]
fn the_kit_offers_the_draft_tools() {
    let names = tools::tool_names(kit());
    for tool in ["html_draft_ready", "html_draft_reopen"] {
        assert!(names.iter().any(|name| name == tool), "{tool} in {names:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_forks_compares_merges_and_discards_through_the_headless_kit() {
    let f = Drafts::new();

    // The agent's edit goes to its draft, a KDM state the headless kit forked; the file is as it was.
    let ran = f.set_in_draft(DRAFTED).await;
    assert_eq!(ran["draft"]["state"], "open", "{ran}");
    assert!(ran["draft"]["version"].as_str().is_some_and(|version| !version.is_empty()), "{ran}");
    assert_eq!(f.file(), PAGE, "a draft leaves the file as it is");
    let listed = drafts::list(&f.workspace);
    assert_eq!(listed.len(), 1, "{listed:?}");
    assert_eq!(listed[0]["mode"], "kdmState", "the draft is a fork of the page's KDM state: {listed:?}");
    assert_eq!(listed[0]["stale"], false, "{listed:?}");
    assert_eq!(f.source(true).await, DRAFTED);
    assert_eq!(f.source(false).await, PAGE, "the file's page is unchanged");

    // The review: the page's source changed, with both sides drawn.
    let compared = f.compare().await;
    assert_eq!(compared["mode"], "kdmState", "{compared}");
    assert_eq!(compared["stale"], false, "{compared}");
    assert!(compared.get("diffUnavailable").is_none(), "{compared}");
    assert!(compared["diff"]["changed"].as_array().is_some_and(|changed| !changed.is_empty()), "the page changed: {compared}");
    assert!(compared["diff"].to_string().contains("eight"), "the new words are the change: {compared}");
    for side in ["base", "draft"] {
        assert!(compared["previews"][side].as_str().is_some_and(|png| !png.is_empty()), "the {side} is drawn: {}", compared["previews"]);
        assert!(compared["summary"][side].is_string(), "{compared}");
    }

    // Ready for review, then merged: the file holds the draft, and the draft is gone.
    assert_eq!(f.ok("draft_ready", json!({})).await["state"], "ready");
    assert_eq!(f.compare().await["state"], "ready");
    let merged = drafts::merge(&f.kits, FILE, false, None).await.unwrap_or_else(|error| panic!("merge: {}", error.message));
    assert_eq!(merged["merged"], true, "{merged}");
    assert_eq!(f.file(), DRAFTED, "the merged file holds the draft's source");
    assert!(drafts::list(&f.workspace).is_empty());
    assert_eq!(f.source(false).await, DRAFTED, "the kit reads the merged file");

    // A discarded draft leaves the file as it is.
    f.set_in_draft(PAGE).await;
    let discarded = drafts::discard(&f.kits, FILE).await.unwrap_or_else(|error| panic!("discard: {}", error.message));
    assert_eq!(discarded["discarded"], true, "{discarded}");
    assert_eq!(f.file(), DRAFTED, "discarding changes nothing in the file");
    assert!(drafts::list(&f.workspace).is_empty());

    // A draft whose file another program changed since it forked is not merged over that change.
    f.set_in_draft(PAGE).await;
    let theirs = "<!doctype html><title>Plan</title><h1>Concert night</h1><p>Doors at eight.</p>";
    std::fs::write(f.workspace.join(FILE), theirs).unwrap();
    let refused = drafts::merge(&f.kits, FILE, false, None).await.expect_err("a stale draft is not merged");
    assert_eq!(refused.code, "stale", "{}", refused.message);
    assert_eq!(f.file(), theirs, "the refused merge leaves the file as it is");
    drafts::discard(&f.kits, FILE).await.unwrap_or_else(|error| panic!("discard: {}", error.message));

    f.kits.shutdown().await;
    let _ = std::fs::remove_dir_all(&f.workspace);
}
