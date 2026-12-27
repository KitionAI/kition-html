//! Experimental KitDocument adapter. Rendering uses the same CPU engine as the CLI. Under engine
//! contract 2 the page is a KDM state ([`model`], schema `kit.html` v1): commands are its
//! transactions, undo is per person and per agent, and KDM states exchange changes.
use kition_html_engine::{RenderOptions, Resources, SessionHandle};

/// Adds a font file for every page: see [`kition_html_engine::add_font`].
pub use kition_html_engine::add_font;
use kition_html_engine::{lent, package};
use kition_kit::fonts::{FontFamilyEntry, FontFile, FontUse};
use kition_kit::kdm::live_port::LiveRequest;
use kition_kit::kdm::{ActorId, Origin, Schema, asset};
use kition_kit::session::{Damage, KitModel, KitSession, KitSessionDocument, MemoryBlobs, SavedState, history_scope};
use kition_kit::{KitCommand, KitDocument};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::sync::Arc;

/// The editor state `inspect()` reports: the viewport the page is laid out in (`width` and
/// `height`), which the editor sets, not the page. kition-headless leaves it out of what an agent
/// reads (its volatile keys), and `kit.json` declares the same list as `engine.editorState`.
pub const EDITOR_STATE: &[&str] = &["width", "height"];
/// The viewport, in CSS pixels, an agent's preview lays every page out in: a page has no size of
/// its own, and a host without an editor ([`agent_viewport_only`]) sets none.
pub const AGENT_VIEWPORT: (u32, u32) = (640, 480);
/// The size kition-headless asks a new page for when its host names none (its `DEFAULT_SIZE`).
const HOST_DEFAULT_SIZE: (u32, u32) = (1920, 1080);
static AGENT_VIEWPORT_ONLY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Makes every new page of this process lay out in [`AGENT_VIEWPORT`] and refuse another size: the
/// headless executable calls it, since an agent can neither read nor keep a viewport (it is the
/// editor's view, not the page), so `html_create {size}` would set what nothing reads back.
pub fn agent_viewport_only() {
    AGENT_VIEWPORT_ONLY.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Where the preview places the page's folder (`kition_html_engine`'s base URL is
/// `https://kit.invalid/cases/document.html`): a file the page links relative to itself, in its
/// folder or below, is asked for under it.
pub const PAGE_FOLDER: &str = "/cases/";

fn font_use((font_family, weight, italic): lent::Use) -> FontUse {
    FontUse { font_family, weight: Some(weight), italic: Some(italic) }
}

pub mod check;
pub mod comments;
#[cfg(test)]
mod comments_tests;
mod common;
#[cfg(test)]
mod common_tests;
#[cfg(test)]
mod conformance;
#[cfg(test)]
mod edit_tests;
mod files;
#[cfg(test)]
mod kdm_state_tests;
pub mod model;
mod movie;
#[cfg(test)]
mod saved_tests;
#[cfg(test)]
mod size_tests;
#[cfg(test)]
mod source_tests;
#[cfg(test)]
mod stored_values_tests;
#[cfg(test)]
#[path = "../tests/common/mod.rs"]
mod test_fonts;
mod view;

use model::{HtmlModel, check_size, validate_source, write_source};

/// The commands an agent runs (agent-interface standard, section 4: the kit's own check is an
/// allow-list). With the commands `kit.json` keeps for a person (`agent.editorOnly`) they hold
/// every command of the catalogue exactly once; a command new to the kit is a person's until it is
/// listed here.
pub const AGENT_COMMANDS: &[&str] = &[
    "file.setSource",
    "file.export",
    "preview.click",
    "preview.advance",
    "edit.undo",
    "edit.redo",
    "comment.list",
    "comment.add",
    "comment.reply",
    "comment.edit",
    "comment.resolve",
    "comment.move",
    "comment.delete",
];

/// `kit.json`'s `agent.editorOnly`: each command (or `command#parameter`) kept for a person, with
/// what an agent uses instead.
pub fn editor_only() -> &'static [(String, String)] {
    static EDITOR_ONLY: std::sync::OnceLock<Vec<(String, String)>> = std::sync::OnceLock::new();
    EDITOR_ONLY.get_or_init(|| {
        let manifest: Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap_or(Value::Null);
        manifest
            .pointer("/agent/editorOnly")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .map(|(key, instead)| (key.clone(), instead.as_str().unwrap_or_default().to_owned()))
            .collect()
    })
}

/// Refuses an agent's call of a command not offered to agents ([`AGENT_COMMANDS`]), naming what an
/// agent uses instead when `agent.editorOnly` says it. Runs before the command.
fn refuse_unoffered(command: &str) -> Result<(), String> {
    if AGENT_COMMANDS.contains(&command) {
        return Ok(());
    }
    match editor_only().iter().find(|(key, _)| key == command) {
        Some((_, instead)) => Err(format!("`{command}` is the editor's, not an agent's command: use {instead}")),
        None => Err(format!("`{command}` is not offered to agents: html_commands lists the commands an agent runs")),
    }
}

/// The person a command from the in-page editor runs for when the host names none.
fn local_person() -> Origin {
    Origin::person("person:local")
}

const NEW_PAGE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Untitled HTML</title></head><body></body></html>";

pub struct HtmlDocument {
    session: KitSession<HtmlModel>,
    /// Whether the page, its comment threads among it, has changes its file does not (engine contract E4).
    saved: SavedState,
    /// The source the preview was last laid out from: a change that leaves it (a comment) keeps
    /// the preview and its scripts' state.
    previewed: String,
    revision: u64,
    options: RenderOptions,
    /// Whether the page is shown to the end of its content, as it is until a host sets a viewport
    /// ([`set_viewport`](Self::set_viewport)), which is then all that is shown.
    whole_page: bool,
    resources: Resources,
    /// Files handed over for a movie that the preview was not given (`movie.rs`).
    movie_files: Resources,
    /// The part of the page drawn last, for what is drawn from it again ([`view::Shown`]).
    cache: RefCell<Option<view::Shown>>,
    /// The size of what is shown ([`KitDocument::width`], [`KitDocument::height`]), once laid out.
    size: std::cell::Cell<Option<(u32, u32)>>,
    script: RefCell<Option<SessionHandle>>,
    /// The page's size as a movie opens it, with the movie's files and the fonts there are
    /// ([`movie_pictures`](Self::movie_pictures)); none until it is measured.
    movie_opens: std::cell::Cell<Option<(u32, u32)>>,
    /// The fonts the page was last laid out with: the kit's ([`kition_html_engine::fonts_generation`])
    /// and those the host lent ([`lent::generation`]).
    fonts: std::cell::Cell<(u64, u64)>,
    /// How the text of the page as it is now is set, once it was asked for
    /// ([`font_families`](KitDocument::font_families)).
    text: RefCell<Option<Vec<lent::PageText>>>,
    /// Whether the page ran on since it was laid out: a click, its scripts' time.
    ran: std::cell::Cell<bool>,
    /// Whether a click changed the page since it was laid out: what it opened is the person's.
    clicked: std::cell::Cell<bool>,
    /// Whether the source as it is was looked through for the package's fonts it needs.
    fonts_looked: std::cell::Cell<bool>,
    /// Where the last `edit.find` stood in the source (not part of the page).
    find: common::FindState,
}

impl HtmlDocument {
    /// Each command's parameter schema, as the catalogue offers it to agents; read once, since a
    /// command's parameters do not change with the page.
    fn parameter_schemas(&self) -> &'static std::collections::HashMap<String, Value> {
        static SCHEMAS: std::sync::OnceLock<std::collections::HashMap<String, Value>> = std::sync::OnceLock::new();
        SCHEMAS.get_or_init(|| self.commands().into_iter().filter_map(|command| Some((command.id, command.schema?))).collect())
    }

    fn from_session(session: KitSession<HtmlModel>) -> Self {
        #[cfg(test)]
        test_fonts::give_inter();
        Self {
            saved: SavedState::opened(session.kdm_state()),
            previewed: session.model().source().to_owned(),
            session,
            revision: 0,
            options: RenderOptions::default(),
            whole_page: true,
            resources: Resources::new(),
            movie_files: Resources::new(),
            cache: RefCell::new(None),
            size: std::cell::Cell::new(None),
            script: RefCell::new(None),
            movie_opens: std::cell::Cell::new(None),
            fonts: std::cell::Cell::new((kition_html_engine::fonts_generation(), lent::generation())),
            text: RefCell::new(None),
            ran: std::cell::Cell::new(false),
            clicked: std::cell::Cell::new(false),
            fonts_looked: std::cell::Cell::new(false),
            find: common::FindState::default(),
        }
    }

    /// A page laid out before a font came draws again with it: from its start, so that its scripts
    /// measure text in that font. One that a click changed keeps where it is, and so does one that only
    /// ran on when the host lent the font: text the page brought up is what the font was asked for. A
    /// page with text of an SVG image or on a canvas to set in that font starts again all the same: a
    /// script drew the canvas once, and only the start draws it as if the font had been there.
    fn follow_fonts(&self) {
        let now = (kition_html_engine::fonts_generation(), lent::generation());
        let before = self.fonts.replace(now);
        if before == now {
            return;
        }
        let kept = self.clicked.get() || (before.0 == now.0 && self.ran.get());
        if kept && self.script.borrow().as_ref().is_some_and(|session| session.add_fonts() == Ok(true)) {
            self.movie_opens.set(None);
            self.draw_again();
        } else {
            self.lay_out_again();
        }
    }

    /// The page's HTML source.
    pub fn source(&self) -> &str {
        self.session.model().source()
    }

    /// Hands the preview a file the page loads: under `/assets/` (the host's fonts, `--assets`), or
    /// under [`PAGE_FOLDER`], a file of the page's own folder (or below it) as the editor read it
    /// from the workspace ([`missing_resources`](Self::missing_resources)).
    pub fn set_resource(&mut self, path: String, bytes: Vec<u8>) -> Result<(), String> {
        Self::check_resource_path(&path)?;
        self.supply(path, bytes)
    }

    fn check_resource_path(path: &str) -> Result<(), String> {
        if !(path.starts_with("/assets/") || path.starts_with(PAGE_FOLDER))
            || path.split('/').skip(2).any(|part| part.is_empty() || part == "." || part == "..")
        {
            return Err(format!("resource paths must be under /assets/ or {PAGE_FOLDER}"));
        }
        Ok(())
    }

    /// Every supplied file shares 64 MiB, those handed over for a movie among them: whether one of
    /// `size` bytes under `key` still fits.
    fn check_resource_size(&self, key: &str, size: usize) -> Result<(), String> {
        let files = self.resources.iter().chain(&self.movie_files);
        let total: usize = files.filter(|(known, _)| *known != key).map(|(_, bytes)| bytes.len()).sum();
        if total.saturating_add(size) > 64 * 1024 * 1024 { Err("resource bundle exceeds 64 MiB".into()) } else { Ok(()) }
    }

    /// Keeps `bytes` for the preview under `key`, within the 64 MiB every supplied file shares,
    /// and lays the page out again with them.
    fn supply(&mut self, key: String, bytes: Vec<u8>) -> Result<(), String> {
        self.check_resource_size(&key, bytes.len())?;
        if let Ok(text) = std::str::from_utf8(&bytes) {
            package::want_for(text);
        }
        self.resources.insert(key, bytes);
        self.lay_out_again();
        Ok(())
    }

    /// Hands the preview the bytes of an asset the page names, `reference` (`kition-asset:<sha256>`,
    /// `KitModel` M30), as the editor read them from the host's asset store (`asset.get`,
    /// [`missing_assets`](Self::missing_assets)): not an edit, never saved. Refuses anything but an
    /// asset reference, and bytes that do not hash to it, so a reference draws only its own bytes.
    /// Answers whether the preview did not hold them yet.
    pub fn set_asset(&mut self, reference: &str, bytes: Vec<u8>) -> Result<bool, String> {
        let Some(hash) = asset::asset_hash_of(reference) else {
            return Err(format!("invalid-params: `{reference}` is not an asset reference (kition-asset:<sha256>)"));
        };
        if asset::sha256_hex(&bytes) != hash {
            return Err(format!("invalid-params: the bytes do not hash to `{reference}`"));
        }
        let key = asset::asset_ref(hash);
        if self.resources.contains_key(&key) {
            return Ok(false);
        }
        self.supply(key, bytes)?;
        Ok(true)
    }

    /// The assets the preview asked for and does not hold: their references
    /// (`kition-asset:<sha256>`), each once. A malformed reference (`kition-asset:` and
    /// anything but 64 lower-case hexadecimal characters) names no asset and is not one of them;
    /// like an asset the host does not hold, it stays reported missing.
    pub fn missing_assets(&self) -> Vec<String> {
        let messages = self.diagnostics().unwrap_or_default();
        let mut found: Vec<String> = messages
            .iter()
            .filter_map(|message| message.split_once("resource-unavailable: ").map(|(_, url)| url))
            .filter_map(|url| url.split_whitespace().next())
            .filter(|url| asset::asset_hash_of(url).is_some() && !self.resources.contains_key(*url))
            .map(str::to_owned)
            .collect();
        found.sort();
        found.dedup();
        found
    }

    /// The files of the page's folder the preview asked for and did not have: their paths under
    /// [`PAGE_FOLDER`], as the preview's URLs write them (percent-encoded, without query or
    /// fragment), each once. A reference that leaves the page's folder (`../`, `/x`) or names
    /// another address is not one of them: it stays reported missing.
    pub fn missing_resources(&self) -> Vec<String> {
        let messages = self.diagnostics().unwrap_or_default();
        let mut found: Vec<String> = messages
            .iter()
            .filter_map(|message| message.split_once("resource-unavailable: ").map(|(_, url)| url))
            .filter_map(|url| url.split_whitespace().next())
            .filter_map(|url| url.strip_prefix("https://kit.invalid"))
            .map(|path| path.split(['?', '#']).next().unwrap_or(path))
            .filter(|path| path.len() > PAGE_FOLDER.len() && path.starts_with(PAGE_FOLDER) && !self.resources.contains_key(*path))
            .map(str::to_owned)
            .collect();
        found.sort();
        found.dedup();
        found
    }

    pub fn set_viewport(&mut self, width: u32, height: u32, dark: bool) -> Result<(), String> {
        if width == 0 || height == 0 || u64::from(width) * u64::from(height) > 16_777_216 {
            return Err("viewport must contain 1 to 16,777,216 pixels".into());
        }
        self.options = RenderOptions { width, height, dark, scale: 1.0 };
        self.whole_page = false;
        self.lay_out_again();
        Ok(())
    }

    fn with_session<T>(&self, call: impl FnOnce(&SessionHandle) -> Result<T, String>) -> Result<T, String> {
        self.follow_fonts();
        if self.script.borrow().is_none() {
            let session = SessionHandle::new(self.source().to_owned(), self.resources.clone(), self.options.clone())?;
            if self.movie_files.is_empty() {
                self.movie_opens.set(Some(session.page_size()?));
            }
            self.script.replace(Some(session));
        }
        let script = self.script.borrow();
        call(script.as_ref().ok_or("script session is unavailable")?)
    }

    pub fn render_png(&self) -> Result<Vec<u8>, String> {
        self.with_session(|session| if self.whole_page { session.page_frame(1.0) } else { session.frame(1.0) })?.png()
    }

    /// The element of the page under point (`x`, `y`) (CSS pixels from the page's top-left corner,
    /// as `preview.click` takes them) as the preview shows it now, for the editor's comments:
    /// `{ tag, text, x, y, width, height }` as JSON, or `None` over the page itself. Changes nothing.
    pub fn element_at(&self, x: f64, y: f64) -> Result<Option<String>, String> {
        let found = self.with_session(|session| session.element_at(x as f32, y as f32))?;
        found.map(|element| serde_json::to_string(&element).map_err(|error| error.to_string())).transpose()
    }

    /// `file.render`: the page to the end of its content as a PNG, or the element `target` names with
    /// what is around it, at `scale` within `maxSize`.
    fn render_picture(&self, params: &Value) -> Result<Value, String> {
        let target = common::render_target(params)?;
        // Laid out in the page's viewport either way; `maxSize` is the picture's.
        let wanted = common::render_scale(&json!({ "scale": params["scale"] }), 1, 1)?;
        let at = wanted.max(1.0);
        let (frame, page) = self.with_session(|session| {
            let frame = match target {
                Some(path) => session.element_frame(path, at)?,
                None => session.page_frame(at)?,
            };
            Ok((frame, session.page_size()?))
        })?;
        let side = |pixels: u32| (f64::from(pixels) / at).round() as u32;
        let shown = (side(frame.width), side(frame.height));
        let scale = common::render_scale(params, shown.0, shown.1)?;
        let mut picture = if scale < at { common::picture(&common::smaller(&frame, scale / at), scale)? } else { common::picture(&frame, scale)? };
        // The page goes on beyond the picture: how far, so the rest is asked for with `target`.
        if target.is_none() && (page.0 > shown.0 || page.1 > shown.1) {
            picture["page"] = json!({ "width": page.0, "height": page.1 });
        }
        Ok(picture)
    }

    /// `edit.find`: the next match of the query in the source (the previous with `backward`).
    fn find_text(&mut self, params: &Value) -> Result<Value, String> {
        let query = common::Query::of("edit.find", params)?;
        let backward = common::flag("edit.find", params, "backward")?;
        Ok(self.show_match(query, backward, None))
    }

    /// Shows a match of `query` (after the one shown, with the same query) and answers it.
    fn show_match(&mut self, query: common::Query, backward: bool, from: Option<usize>) -> Value {
        let source = self.session.model().source();
        let found = common::matches(source, &query);
        let again = from.is_none() && self.find.query.as_ref() == Some(&query);
        let at = from.unwrap_or(self.find.from).min(source.len());
        let shown = common::choose(&found, at, again, backward);
        let answer = common::answer(source, &found, shown);
        self.find = common::FindState { query: Some(query), from: shown.map_or(at, |index| found[index].0) };
        answer
    }

    /// `edit.replace`: replaces the match shown and shows the next, or every match with `all`, as
    /// one undo step. Without a match shown it shows the next and replaces nothing.
    fn replace_text(&mut self, params: &Value, origin: &Origin) -> Result<Value, String> {
        let query = common::Query::of("edit.replace", params)?;
        let replacement = params.get("replacement").and_then(Value::as_str).ok_or("edit.replace: `replacement` must be a string")?.to_owned();
        let all = common::flag("edit.replace", params, "all")?;
        let source = self.source().to_owned();
        let found = common::matches(&source, &query);
        let replace: Vec<(usize, usize)> = if all {
            found.clone()
        } else {
            let shown = (self.find.query.as_ref() == Some(&query)).then(|| found.iter().find(|(start, _)| *start == self.find.from)).flatten();
            match shown {
                Some(range) => vec![*range],
                None => {
                    let mut answer = self.show_match(query, false, None);
                    if let Some(object) = answer.as_object_mut() {
                        object.insert("replaced".into(), json!(0));
                    }
                    return Ok(answer);
                }
            }
        };
        // Its size first: a short text in many places can become more than memory holds.
        let removed: usize = replace.iter().map(|(start, end)| end - start).sum();
        let size = (source.len() - removed).saturating_add(replace.len().saturating_mul(replacement.len()));
        check_size(size)?;
        let mut next = String::with_capacity(size);
        let mut copied = 0;
        for (start, end) in &replace {
            next.push_str(&source[copied..*start]);
            next.push_str(&replacement);
            copied = *end;
        }
        next.push_str(&source[copied..]);
        let after = replace.first().map_or(0, |(start, _)| start + replacement.len());
        if !replace.is_empty() {
            validate_source(&next)?;
            let (_, damage) = self.session.execute(origin, |model, tx| write_source(tx, model.source(), &next))?;
            self.changed(&damage);
        }
        let mut answer = if all {
            self.find = common::FindState { query: Some(query.clone()), from: 0 };
            let left = common::matches(self.source(), &query);
            common::answer(self.source(), &left, None)
        } else {
            self.show_match(query, false, Some(after))
        };
        if let Some(object) = answer.as_object_mut() {
            object.insert("replaced".into(), json!(replace.len()));
        }
        Ok(answer)
    }

    /// The page changed (a command, another KDM state's changes): a new revision, unsaved, and the
    /// preview starts again from the new source.
    fn changed(&mut self, damage: &Damage) {
        if *damage == Damage::None {
            return;
        }
        self.saved.changed();
        self.revision += 1;
        if self.previewed != self.source() {
            self.previewed = self.source().to_owned();
            self.fonts_looked.set(false);
            self.lay_out_again();
        }
    }

    /// [`Self::changed`] by an undo, a redo, or what came in from another KDM state: a page that is again
    /// what its file holds has no unsaved changes.
    fn stepped(&mut self, damage: &Damage) {
        self.changed(damage);
        if self.saved.unsaved() {
            self.saved.stepped(self.session.kdm_state());
        }
    }

    /// A comment write through kition-sdk's comment commands (`kition_kit::comments`, with the
    /// page's anchor): one transaction of the caller, written as them and dated now. Only the
    /// page's own person names another author or a time (an import, the host naming its person).
    /// The caller has the session's comment role (`KitSession::comment_caller`, KitCommon CM-C12).
    fn comment_write(&mut self, command: &str, params: &Value, origin: &Origin) -> Result<Value, String> {
        let mut caller = self.session.comment_caller(origin);
        caller.person = *origin == local_person();
        let (value, damage) =
            self.session.execute(origin, |_, tx| kition_kit::comments::write(tx, command, params, &caller, &comments::PageAnchors))?;
        self.changed(&damage);
        Ok(value)
    }

    /// The KDM state's document id (stable across saves; never the file's path).
    pub fn doc_id(&self) -> String {
        self.session.kdm_state().doc_id().to_string()
    }

    /// Opens the file `bytes` with the KDM state the host stored for it (`snapshot`), so the page
    /// keeps its KDM identity and history across sessions. What the file holds that the KDM state
    /// does not is recorded as one `system` import change. Empty `bytes` open the KDM state alone,
    /// without a file (a file that is there and empty: [`HtmlDocument::open_file_with_kdm_state`]).
    /// A KDM state that does not open (damaged, of another kit, a newer schema) is ignored and the
    /// file opens as [`KitDocument::open`] opens it. A page references no blobs.
    pub fn open_with_kdm_state(name: &str, bytes: &[u8], snapshot: &[u8], blobs: &[u8]) -> Result<Self, String> {
        Self::open_stored(name, (!bytes.is_empty()).then_some(bytes), snapshot, blobs)
    }

    /// The same for a file the host read: an empty one was emptied, and its page is empty.
    pub fn open_file_with_kdm_state(name: &str, bytes: &[u8], snapshot: &[u8], blobs: &[u8]) -> Result<Self, String> {
        Self::open_stored(name, Some(bytes), snapshot, blobs)
    }

    fn open_stored(name: &str, file: Option<&[u8]>, snapshot: &[u8], blobs: &[u8]) -> Result<Self, String> {
        check_no_blobs(blobs)?;
        let mut session = match KitSession::<HtmlModel>::open_snapshot(snapshot, Box::new(MemoryBlobs::default()), ActorId::random()) {
            Ok(session) => session,
            Err(error) => {
                return match file {
                    Some(bytes) => Self::open(name, bytes),
                    None => Err(format!("the stored KDM state does not open: {error}")),
                };
            }
        };
        if let Some(bytes) = file {
            model::check_name(name)?;
            let incoming = model::source_of(bytes)?;
            let current = session.model().source().to_owned();
            if current != incoming {
                session.execute(&Origin::system("import"), |_, tx| write_source(tx, &current, incoming))?;
            }
        }
        Ok(Self::from_session(session))
    }

    /// Every blob the KDM state references: none.
    pub fn blobs(&self) -> Vec<u8> {
        Vec::new()
    }

    /// Takes a peer's blobs: a page has none, so only an empty bundle is accepted.
    pub fn add_blobs(&mut self, bytes: &[u8]) -> Result<(), String> {
        check_no_blobs(bytes)
    }
}

/// A page takes no blobs: an empty bundle is fine, anything else is refused.
fn check_no_blobs(blobs: &[u8]) -> Result<(), String> {
    if blobs.is_empty() { Ok(()) } else { Err("an HTML page references no blobs; the bundle must be empty".into()) }
}

impl KitDocument for HtmlDocument {
    /// The object model's operations leave a page that opens again, as `file.setSource` does.
    fn batch_settler(&self) -> Option<kition_kit::BatchSettler> {
        Some(Box::new(|tx| {
            let source = tx.text(&model::root_id(), model::SOURCE).map_err(|error| error.to_string())?;
            validate_source(&source)
        }))
    }
    /// A committed run of the object model's operations is a change as a command's is. One that came in as
    /// another KDM state's change was taken in already ([`KitSessionDocument::import_changes`]).
    fn batch_applied(&mut self) {
        let damage = if self.previewed == self.source() { Damage::None } else { Damage::Full };
        self.changed(&damage);
        self.saved.stepped(self.session.kdm_state());
    }
    fn open(name: &str, bytes: &[u8]) -> Result<Self, String> {
        Ok(Self::from_session(KitSession::<HtmlModel>::import(name, bytes, Box::new(MemoryBlobs::default()), ActorId::random())?))
    }
    fn create(_name: &str, width: u32, height: u32) -> Result<Self, String> {
        let (width, height) = if AGENT_VIEWPORT_ONLY.load(std::sync::atomic::Ordering::Relaxed) {
            if ![AGENT_VIEWPORT, HOST_DEFAULT_SIZE].contains(&(width, height)) {
                return Err(format!(
                    "invalid-params: `size` is {width} x {height}: a page has no size, and your preview is always {} x {} CSS pixels; leave `size` out",
                    AGENT_VIEWPORT.0, AGENT_VIEWPORT.1
                ));
            }
            AGENT_VIEWPORT
        } else {
            (width, height)
        };
        let kdm_state = model::create_kdm_state(NEW_PAGE, ActorId::random(), &Origin::system("create"))?;
        let mut doc = Self::from_session(KitSession::from_kdm_state(kdm_state, Box::new(MemoryBlobs::default()))?);
        doc.set_viewport(width, height, false)?;
        // The size a new page is made with is what it is laid out in, not the most it shows.
        doc.whole_page = true;
        Ok(doc)
    }
    fn width(&self) -> u32 {
        self.shown_size().0
    }
    fn height(&self) -> u32 {
        self.shown_size().1
    }
    /// The files of the package the page's source, and the files it loads, need.
    fn package_resources(&self) -> Vec<String> {
        if !self.fonts_looked.replace(true) {
            package::want_for(self.source());
        }
        kition_kit::resources::paths(kition_kit::resources::FONTS, package::wanted())
    }
    fn add_package_resource(path: &str, bytes: Vec<u8>) -> bool {
        kition_kit::resources::file_of(kition_kit::resources::FONTS, path).is_some_and(|file| package::add(file, &bytes) > 0)
    }
    /// The families the page's text names that the host can lend, each until the text has a font for
    /// every character. Nothing before the host said what it has, so a page is not laid out for it.
    fn font_families(&self) -> Vec<FontUse> {
        if !lent::can_lend_any() {
            return Vec::new();
        }
        self.follow_fonts();
        if self.text.borrow().is_none() {
            // A page that cannot be laid out draws no text.
            let text = self.with_session(SessionHandle::page_text).unwrap_or_default();
            self.text.replace(Some(text));
        }
        lent::wanted(self.text.borrow().as_deref().unwrap_or_default()).into_iter().map(font_use).collect()
    }
    /// The families of the text a movie shows, which the preview may not have shown yet.
    fn command_fonts(&self, command: &str, params: &Value) -> Vec<FontUse> {
        if command != "file.export" || !lent::can_lend_any() {
            return Vec::new();
        }
        self.movie_fonts(params).unwrap_or_default().into_iter().map(font_use).collect()
    }
    fn add_fonts(files: Vec<FontFile>) -> usize {
        lent::add(files.into_iter().map(|file| (file.bytes, file.indices)).collect())
    }
    fn set_font_families(families: &[FontFamilyEntry]) {
        lent::set_lendable(families.iter().map(|family| (family.font_family.clone(), family.local_names.clone())));
    }
    /// What is in the page: its title and how long its source is, `empty` for a new one.
    fn summary(&self) -> String {
        let source = self.source();
        if source.trim().is_empty() || source == NEW_PAGE {
            return "empty".to_owned();
        }
        let size = match common::lines(source) {
            1 => "1 line of HTML".to_owned(),
            lines => format!("{lines} lines of HTML"),
        };
        match common::title(source) {
            Some(title) => format!("{title}: {size}"),
            None => size,
        }
    }
    fn revision(&self) -> u64 {
        self.revision
    }
    fn dirty(&self) -> bool {
        self.saved.unsaved()
    }
    fn render(&self, x: f64, y: f64, scale: f64, width: u32, height: u32) -> Result<Vec<u8>, String> {
        if !x.is_finite()
            || !y.is_finite()
            || !scale.is_finite()
            || scale <= 0.0
            || scale > 4.0
            || width == 0
            || height == 0
            || width > kition_kit::MAX_RENDER_SIDE
            || height > kition_kit::MAX_RENDER_SIDE
            || u64::from(width) * u64::from(height) > view::MAX_PIXELS
        {
            return Err("invalid render region".into());
        }
        self.render_view(x, y, scale, width, height)
    }
    fn render_area(&self, x0: i32, y0: i32, x1: i32, y1: i32, width: u32, height: u32) -> Result<Vec<u8>, String> {
        if x1 <= x0
            || y1 <= y0
            || width == 0
            || height == 0
            || width > kition_kit::MAX_RENDER_SIDE
            || height > kition_kit::MAX_RENDER_SIDE
            || u64::from(width) * u64::from(height) > view::MAX_PIXELS
            || (i64::from(x1) - i64::from(x0)).saturating_mul(i64::from(y1) - i64::from(y0)) > view::MAX_PIXELS as i64
        {
            return Err("invalid render area".into());
        }
        self.render_reduced([x0, y0, x1, y1], width, height)
    }
    fn execute(&mut self, command: &str, params: Value) -> Result<Value, String> {
        self.execute_as(command, params, &local_person())
    }
    fn inspect(&self) -> Result<Value, String> {
        Ok(json!({"canUndo":self.session.can_undo(),"canRedo":self.session.can_redo(),
        "width":self.options.width,"height":self.options.height,"source":self.source(),"javascript":true,"engine":"Blitz CPU"}))
    }
    /// What an agent reads through the person's editor (`ai/inspect`), as `html_inspect` answers it:
    /// [`KitDocument::inspect`] without the editor's state ([`EDITOR_STATE`], the person's viewport),
    /// which kition-headless leaves out of what an agent reads.
    fn agent_inspect(&self) -> Result<Value, String> {
        Ok(kition_kit::document_content(self.inspect()?, EDITOR_STATE))
    }
    /// The commands an agent is offered through the person's editor (`ai/commands`), as the
    /// headless kit lists them to `html_commands`: those of the allow-list ([`AGENT_COMMANDS`]),
    /// none of those kit.json keeps for a person (`agent.editorOnly`). Only the dedicated
    /// `html_export` tool calls the byte-producing command. It is never a run step.
    fn agent_commands(&self) -> Vec<KitCommand> {
        self.commands().into_iter().filter(|command| command.id != "file.export" && AGENT_COMMANDS.contains(&command.id.as_str())).collect()
    }
    fn commands(&self) -> Vec<KitCommand> {
        let mut commands = [
            (
                "file.export",
                "Export movie",
                "Renders an MP4 with automatic sound from page load. Use duration in milliseconds (1 to 60000, default 3000) and fps (1 to 60, default 24). The preview and source stay unchanged.",
                true,
                Some("{ format: mp4, duration?: int, fps?: int }"),
            ),
            (
                "file.setSource",
                "Replace HTML",
                "Replaces the whole page with `source` (an HTML document, at most 8 MiB) as one undo step; answers `changed: false` when the source is already the same. The one way an agent writes the page: send the whole source `html_inspect` read (`details.source`), changed where asked.",
                true,
                Some("{source: string, base?: string}"),
            ),
            (
                "preview.click",
                "Click preview",
                "Clicks the rendered page at `x`, `y` (CSS pixels from the page's top-left) so its scripts react, without changing the saved source; answers whether the rendered page changed.",
                true,
                Some("{ x: number, y: number }"),
            ),
            (
                "preview.advance",
                "Advance preview time",
                "Runs the page's timers and animations forward by `duration` (a whole number of milliseconds, at most 1000), without changing the saved source; answers whether the rendered page changed.",
                true,
                Some("{ duration: int }"),
            ),
            (
                "edit.find",
                "Find",
                "Finds `text` in the page's HTML source: the next match after the one shown (the previous with `backward`), wrapping around; `matchCase` and `wholeWord` as in a find bar. Answers `count` (the matches), `current` (the one shown, from 1; 0 for none) and its `start` and `end` in the source, in Unicode scalar values (characters). Changes nothing.",
                true,
                Some("{ text: string, matchCase?: boolean, wholeWord?: boolean, backward?: boolean }"),
            ),
            (
                "edit.replace",
                "Replace",
                "Replaces the match of `text` that `edit.find` shows with `replacement` and shows the next (without one shown, shows the next and replaces nothing), or every match with `all`, as one undo step. Answers `count`, `current`, `start` and `end` as `edit.find` does, and `replaced`.",
                true,
                Some("{ text: string, replacement: string, matchCase?: boolean, wholeWord?: boolean, all?: boolean }"),
            ),
            (
                "file.inspect",
                "Inspect",
                "Reads the whole page: its HTML source, its title (the text of its first `<title>`, left out when it has none), and its size in bytes, characters and lines. Changes nothing.",
                true,
                None,
            ),
            (
                "file.render",
                "Preview the page",
                "Draws the page as a PNG for looking at it, with its scripts as they ran: laid out in its viewport and drawn to the end of its content, at least the viewport and at most 1920 x 2880 CSS pixels (then `page` answers the whole page's size). With `target` it draws one element of it, wherever on the page it is, with a margin: `path` is a CSS selector (a diagnostic's `target.path`), the first element it names. `scale` device pixels per CSS pixel (1 by default, at most 2), smaller when `maxSize` (the longer side in pixels, 16 to 4096) asks for it. Answers `png` (base64), `pixelWidth`, `pixelHeight` (the picture's size in its own pixels) and `scale`. Changes nothing.",
                true,
                Some("{ target?: { path: string }, scale?: number, maxSize?: int }"),
            ),
            (
                "file.properties",
                "Properties",
                "Reads the page's facts (its title, and its size in bytes, characters and lines) as `facts`, `{ label, value }` rows; `metadata` is empty: a page has nothing to change but its source.",
                true,
                None,
            ),
            (
                "edit.undo",
                "Undo",
                "Takes back the caller's own last step (a source or comment write) without touching anyone else's edits.",
                self.session.can_undo(),
                Some("{ scope?: \"person\" | \"agent\" }"),
            ),
            (
                "edit.redo",
                "Redo",
                "Applies again the step the caller's last undo took back, in the same history as `edit.undo`.",
                self.session.can_redo(),
                Some("{ scope?: \"person\" | \"agent\" }"),
            ),
        ]
        .into_iter()
        .map(|(id, title, description, enabled, params)| {
            KitCommand {
                id: id.into(),
                title: title.into(),
                description: description.into(),
                output_schema: output_schema(id),
                menu: matches!(id, "file.setSource" | "edit.find" | "edit.replace" | "edit.undo" | "edit.redo").then(|| vec!["Edit".into()]),
                mutates: !matches!(id, "file.export" | "preview.click" | "preview.advance" | "edit.find" | "file.inspect" | "file.render" | "file.properties"),
                enabled,
                params: params.map(str::to_owned),
                // `source` is published required, so the editor asks for it (Edit › Replace HTML…)
                // instead of running the command without it.
                notation_required: id == "file.setSource",
                schema: parameter_schema(id),
                ..Default::default()
            }
            .with_kit_schema()
        })
        .collect::<Vec<_>>();
        commands.extend(comments::commands());
        commands.extend(kition_kit::comments::navigation_commands());
        kition_kit::files::declare(&mut commands, files::FILES);
        commands
    }
    fn exports() -> Vec<&'static str> {
        vec!["mp4"]
    }

    fn export(&self, format: &str, options: &Value) -> Result<Vec<u8>, String> {
        if format != "mp4" {
            return Err(format!("unsupported movie format: {format}"));
        }
        self.render_mp4(options)
    }

    fn save(&self, name: Option<&str>) -> Result<Vec<u8>, String> {
        if name.is_some_and(|name| !model::is_page_name(name)) {
            return Err("save requires .html or .htm".into());
        }
        let bytes = self.session.export(name.unwrap_or("page.html"))?;
        self.saved.gave(self.session.kdm_state());
        Ok(bytes)
    }
    fn mark_saved(&mut self) {
        self.saved.saved(self.session.kdm_state());
    }
    /// The bytes of the last save did not reach the file, which holds what it held before.
    fn save_dropped(&mut self) {
        self.saved.dropped();
    }
    /// What a whole-page write replaces: the page's `source`, so an agent's `file.setSource`
    /// with `basis` is refused as a conflict when another writer (another agent, another
    /// program's edit of the file) changed the source since that revision, instead of writing
    /// over a change the agent never read. The page has no position to depend on.
    ///
    /// What a comment write replaces (a thread's answers and place, a comment's text) is the SDK's
    /// to say, as for every kit (`kition_kit::comments::premise`).
    fn under(&self, command: &str, _: &Value) -> Result<Option<kition_kit::Under>, String> {
        if command != "file.setSource" {
            return Ok(None);
        }
        let page = kition_kit::Premise {
            fields: Some(vec!["source".to_owned()]),
            positions: Some(Vec::new()),
            ..kition_kit::Premise::on(json!(model::root_id().as_str()))
        };
        Ok(Some(kition_kit::Under { premises: vec![page], ..Default::default() }))
    }
    /// A file another program changed under a clean session: its source is written on the
    /// KDM state as one `system` import change, as [`HtmlDocument::open_with_kdm_state`] takes a
    /// changed file, so the undo histories, the comment threads and their ids stay, and an
    /// agent's next write with an older `basis` is refused as a conflict rather than every call
    /// failing until the page is closed.
    fn reconcile_reread(&mut self, fresh: &Self) -> Result<bool, String> {
        // The file says nothing of a comment that is not saved yet.
        let same = !self.dirty();
        let incoming = fresh.source().to_owned();
        let current = self.source().to_owned();
        if incoming != current {
            let (_, damage) = self.session.execute(&Origin::system("import"), |_, tx| write_source(tx, &current, &incoming))?;
            self.changed(&damage);
        }
        self.saved.took_in(self.session.kdm_state(), same);
        Ok(true)
    }
    fn check(&self) -> Vec<kition_kit::diagnostics::Diagnostic> {
        match self.diagnostics() {
            Ok(messages) => {
                let named = if messages.is_empty() { None } else { self.with_session(SessionHandle::elements_naming_files).ok() };
                check::diagnostics(messages, &named.unwrap_or_default())
            }
            // A page the engine cannot render is the render call's error (`render_png`, inspect,
            // the preview), which names it; the check has nothing to say about a page it cannot see.
            Err(_) => Vec::new(),
        }
    }
}

/// The parameters of the commands whose numbers have a unit: a point of the page in CSS pixels,
/// a time in whole milliseconds. The others are read from their notation.
fn parameter_schema(id: &str) -> Option<Value> {
    match id {
        "file.export" => Some(json!({
            "format": {"type":"string","enum":["mp4"],"required":true,"description":"An MP4 movie with autoplay sound"},
            "duration": {"type":"integer","unit":"ms","minimum":1,"maximum":60000,"default":3000,"description":"Movie duration in milliseconds"},
            "fps": {"type":"integer","minimum":1,"maximum":60,"default":24,"description":"Pictures per second"}
        })),
        "preview.click" => Some(json!({
            "x": { "type": "number", "required": true, "unit": "px", "description": "CSS pixels from the page's left edge" },
            "y": { "type": "number", "required": true, "unit": "px", "description": "CSS pixels from the page's top edge" },
        })),
        "preview.advance" => Some(json!({
            "duration": { "type": "integer", "required": true, "unit": "ms", "minimum": 0, "maximum": 1000, "description": "How far to run the page's clock" },
        })),
        _ => None,
    }
}

/// A parameter's value as an error names it: its JSON, or `missing`.
fn shown(value: Option<&Value>) -> String {
    value.map_or_else(|| "missing".to_owned(), Value::to_string)
}

/// What a command that reads answers, for an agent (the commands that edit answer `changed`, or
/// the history's `done`).
fn output_schema(id: &str) -> Option<Value> {
    let found = json!({
        "count": { "type": "integer", "required": true, "description": "How many matches the source has" },
        "current": { "type": "integer", "required": true, "description": "The match shown, from 1; 0 for none" },
        "start": { "type": "integer", "description": "Where the match shown starts in the source, in Unicode scalar values" },
        "end": { "type": "integer", "description": "Where the match shown ends in the source, in Unicode scalar values" },
    });
    match id {
        "file.export" => Some(json!({"type":"object","additionalProperties":false,"properties":{
            "data":{"type":"string","required":true,"description":"Base64 MP4"},
            "mime":{"type":"string","required":true,"description":"Movie MIME type"}
        }})),
        "preview.click" | "preview.advance" => Some(
            json!({"type":"object","additionalProperties":false,"properties":{"changed":{"type":"boolean","required":true,"description":"whether the rendered page changed"}}}),
        ),
        "edit.find" => Some(json!({ "type": "object", "additionalProperties": false, "properties": found })),
        "file.render" => Some(json!({ "type": "object", "additionalProperties": false, "properties": {
            "png": { "type": "string", "required": true, "description": "The picture, base64" },
            "mimeType": { "type": "string", "required": true },
            "pixelWidth": { "type": "integer", "required": true, "unit": "px", "description": "The picture's width in its own pixels" },
            "pixelHeight": { "type": "integer", "required": true, "unit": "px", "description": "The picture's height in its own pixels" },
            "scale": { "type": "number", "required": true, "description": "Pixels per CSS pixel, after maxSize" },
            "page": { "type": "object", "additionalProperties": false, "description": "The whole page's size, when the picture does not show all of it", "properties": {
                "width": { "type": "integer", "required": true, "unit": "px" },
                "height": { "type": "integer", "required": true, "unit": "px" },
            } },
        } })),
        "file.inspect" => Some(json!({ "type": "object", "additionalProperties": false, "properties": {
            "title": { "type": "string", "description": "The text of the page's first <title>; left out when the page has none" },
            "bytes": { "type": "integer", "required": true },
            "characters": { "type": "integer", "required": true },
            "lines": { "type": "integer", "required": true },
            "source": { "type": "string", "required": true, "description": "The page's HTML source" },
        } })),
        "file.properties" => Some(json!({ "type": "object", "additionalProperties": false, "properties": {
            "facts": { "type": "array", "required": true, "items": { "type": "object", "additionalProperties": false, "properties": {
                "label": { "type": "string", "required": true }, "value": { "type": "string", "required": true } } } },
            "metadata": { "type": "object", "required": true, "additionalProperties": true, "description": "What a person may change: nothing on a page" },
        } })),
        _ => None,
    }
}

impl KitSessionDocument for HtmlDocument {
    type Model = HtmlModel;

    fn session(&self) -> &KitSession<HtmlModel> {
        &self.session
    }

    fn session_mut(&mut self) -> &mut KitSession<HtmlModel> {
        &mut self.session
    }

    fn execute_as(&mut self, command: &str, params: Value, origin: &Origin) -> Result<Value, String> {
        // An agent runs only the commands offered to it: the kit's own check is an allow-list.
        if origin.kind == kition_kit::kdm::OriginKind::Agent {
            refuse_unoffered(command)?;
        }
        // A key the command's schema does not name is refused, not ignored (platform rule E7a).
        if let Some(schema) = self.parameter_schemas().get(command) {
            kition_kit::schema::refuse_unknown(command, schema, &params)?;
        }
        match command {
            "file.export" => {
                use base64::Engine as _;
                let mut options = params;
                let format = options.as_object_mut().and_then(|map| map.remove("format"));
                let format = format.as_ref().and_then(Value::as_str).ok_or("file.export requires format mp4")?;
                let bytes = self.export(format, &options)?;
                Ok(json!({"data":base64::engine::general_purpose::STANDARD.encode(bytes),"mime":"video/mp4"}))
            }
            "preview.advance" | "preview.click" => {
                let changed = if command == "preview.advance" {
                    let duration = params.get("duration").and_then(Value::as_u64).filter(|duration| *duration <= 1000).ok_or_else(|| {
                        format!("preview.advance: `duration` is {}: a whole number of milliseconds, 0 to 1000", shown(params.get("duration")))
                    })?;
                    self.with_session(|session| session.advance(duration))?
                } else {
                    let coordinate = |name: &str| {
                        params.get(name).and_then(Value::as_f64).filter(|value| value.is_finite()).ok_or_else(|| {
                            format!("preview.click: `{name}` is {}: a number of CSS pixels from the page's top-left corner", shown(params.get(name)))
                        })
                    };
                    let (x, y) = (coordinate("x")?, coordinate("y")?);
                    let changed = self.with_session(|session| session.click(x as f32, y as f32))?;
                    self.clicked.set(self.clicked.get() || changed);
                    changed
                };
                if changed {
                    self.ran.set(true);
                    self.draw_again();
                }
                Ok(json!({"changed":changed}))
            }
            "file.setSource" => {
                let source = params.get("source").and_then(Value::as_str).ok_or("source must be a string")?;
                // A textarea may still show its preedit or have input queued ahead of a repaint.
                // Apply only the characters changed against the text the writer actually saw.
                let merged;
                let source = if let Some(base) = params.get("base") {
                    let base = base.as_str().ok_or("base must be a string")?;
                    if base.len() > model::MAX_SOURCE_BYTES || source.len() > model::MAX_SOURCE_BYTES {
                        return Err("too-large: HTML source input exceeds 8 MiB".into());
                    }
                    if base == self.source() {
                        source
                    } else {
                        merged = model::merge_input(base, self.source(), source);
                        merged.as_str()
                    }
                } else {
                    source
                };
                validate_source(source)?;
                if source == self.source() {
                    return Ok(json!({"changed":false}));
                }
                let (_, damage) = self.session.execute(origin, |model, tx| write_source(tx, model.source(), source))?;
                self.changed(&damage);
                Ok(json!({"changed":true}))
            }
            "edit.find" => self.find_text(&params),
            "edit.replace" => self.replace_text(&params, origin),
            "file.inspect" => Ok(common::inspect(self.source())),
            "file.render" => self.render_picture(&params),
            "file.properties" => Ok(common::properties(self.source())),
            _ if kition_kit::comments::NAVIGATION.contains(&command) => {
                let listed = comments::list(self.session.kdm_state(), &json!({}))?;
                kition_kit::comments::navigate(command, &params, &listed).map_err(|error| error.to_string())
            }
            "comment.list" => Ok(comments::list(self.session.kdm_state(), &params)?),
            _ if kition_kit::comments::WRITES.contains(&command) => self.comment_write(command, &params, origin),
            // In the scope its `scope` parameter names, else the origin's (E14a, M12a).
            "edit.undo" => {
                let (done, damage) = KitSessionDocument::undo_in(self, history_scope(&params, origin)?)?;
                Ok(json!({ "done": done, "damage": damage }))
            }
            "edit.redo" => {
                let (done, damage) = KitSessionDocument::redo_in(self, history_scope(&params, origin)?)?;
                Ok(json!({ "done": done, "damage": damage }))
            }
            _ => Err(format!("unknown command: {command}")),
        }
    }

    fn import_changes(&mut self, bytes: &[u8]) -> Result<Damage, String> {
        let damage = match LiveRequest::from_import(bytes) {
            Some(request) => request.through(|key| self.session.import_changes(key).map_err(String::from), str::to_owned)?,
            None => self.session.import_changes(bytes)?,
        };
        // The answer to this page's own changes, and another person's undo, may leave it as its file is.
        self.stepped(&damage);
        Ok(damage)
    }

    /// The comments the host stored for the page (`reconcileComments`, once it opened): they are no edit.
    fn reconcile_comments(&mut self, part: &kition_kit::kdm::comments_part::KitionComments) -> Result<Damage, String> {
        let same = !self.dirty();
        let damage = self.session.reconcile_comments(part)?;
        self.saved.took_in(self.session.kdm_state(), same);
        Ok(damage)
    }

    /// A draft merged in (`mergeChanges`, one step of the person's Undo, M12a): a new revision the
    /// preview and `inspect` see, as after a command.
    fn merge_changes(&mut self, bytes: &[u8], origin: &Origin) -> Result<(Option<kition_kit::kdm::UndoScope>, Damage), String> {
        // The draft and the document's own changes may together leave a page that would not open again.
        let merged = self.session.merged_state(bytes)?;
        if let Some(source) = merged["objects"][model::root_id().as_str()][model::SOURCE].as_str() {
            validate_source(source).map_err(|reason| format!("the draft does not go together with the page's changes: {reason}"))?;
        }
        let (scope, damage) = self.session.merge_changes(bytes, origin)?;
        self.changed(&damage);
        Ok((scope, damage))
    }

    /// An earlier state written over the page (`restoreState`), taken in as a merged draft is.
    fn restore_state(&mut self, snapshot: &[u8], origin: &Origin) -> Result<Damage, String> {
        let damage = self.session.restore_state(snapshot, origin)?;
        self.changed(&damage);
        Ok(damage)
    }

    /// The engine's `undo()` and `redo()` members: the person's, keeping the revision current.
    fn undo(&mut self) -> Result<(bool, Damage), String> {
        self.undo_in(kition_kit::kdm::UndoScope::Person)
    }

    fn redo(&mut self) -> Result<(bool, Damage), String> {
        self.redo_in(kition_kit::kdm::UndoScope::Person)
    }

    fn undo_in(&mut self, scope: kition_kit::kdm::UndoScope) -> Result<(bool, Damage), String> {
        let (done, damage) = self.session.undo_in(scope)?;
        self.stepped(&damage);
        Ok((done, damage))
    }

    fn redo_in(&mut self, scope: kition_kit::kdm::UndoScope) -> Result<(bool, Damage), String> {
        let (done, damage) = self.session.redo_in(scope)?;
        self.stepped(&damage);
        Ok((done, damage))
    }
}

/// The object model (`KitObjectModel 1.0`) headless, over the document's change exchange.
impl kition_kit::session::model::KdmStatePort for HtmlDocument {
    fn model_schema(&self) -> Arc<Schema> {
        HtmlModel::schema()
    }

    fn model_export(&mut self, since: &[u8]) -> Result<Vec<u8>, String> {
        kition_kit::session::__export_changes(self, since)
    }

    fn model_import(&mut self, bytes: &[u8]) -> Result<(), String> {
        KitSessionDocument::import_changes(self, bytes).map(|_| ())
    }

    fn model_command(&mut self, command: &str, params: Value, origin: &Origin) -> Result<Value, String> {
        self.execute_as(command, params, origin)
    }

    fn model_commands(&self) -> Vec<KitCommand> {
        self.commands()
    }

    /// A shared page with no file yet: the KDM state alone, failing rather than falling back to an
    /// empty page.
    fn model_open_kdm_state(_name: &str, snapshot: &[u8], blobs: &[u8]) -> Result<Self, String> {
        check_no_blobs(blobs)?;
        let session = KitSession::<HtmlModel>::open_snapshot(snapshot, Box::new(MemoryBlobs::default()), ActorId::random())?;
        Ok(Self::from_session(session))
    }
}

kition_kit::export_kit_document!(HtmlDocument as "HtmlDocument");
kition_kit::export_kit_session!(HtmlDocument as "HtmlDocument");

#[cfg(target_arch = "wasm32")]
mod web {
    use crate::__kition_kit_export::WebDocument;
    use kition_kit::wasm_bindgen::prelude::*;

    #[wasm_bindgen(js_class="HtmlDocument",wasm_bindgen=kition_kit::wasm_bindgen)]
    impl WebDocument {
        #[wasm_bindgen(js_name=setResource)]
        pub fn set_resource(&mut self, path: String, bytes: Vec<u8>) -> Result<(), JsError> {
            self.0.set_resource(path, bytes).map_err(|e| JsError::new(&e))
        }
        #[wasm_bindgen(js_name=missingResources)]
        pub fn missing_resources(&self) -> Vec<String> {
            self.0.missing_resources()
        }
        #[wasm_bindgen(js_name=setAsset)]
        pub fn set_asset(&mut self, reference: &str, bytes: Vec<u8>) -> Result<bool, JsError> {
            self.0.set_asset(reference, bytes).map_err(|e| JsError::new(&e))
        }
        #[wasm_bindgen(js_name=missingAssets)]
        pub fn missing_assets(&self) -> Vec<String> {
            self.0.missing_assets()
        }
        /// The files a movie with `options` (JSON: its `duration` and `fps`) asks for and has not.
        #[wasm_bindgen(js_name=movieMissing)]
        pub fn movie_missing(&self, options: &str) -> Result<Vec<String>, JsError> {
            let options = serde_json::from_str(options).map_err(|e| JsError::new(&e.to_string()))?;
            self.0.movie_missing(&options).map_err(|e| JsError::new(&e))
        }
        #[wasm_bindgen(js_name=setMovieFile)]
        pub fn set_movie_file(&mut self, name: String, bytes: Vec<u8>) -> Result<(), JsError> {
            self.0.set_movie_file(name, bytes).map_err(|e| JsError::new(&e))
        }
        #[wasm_bindgen(js_name=forgetMovieFiles)]
        pub fn forget_movie_files(&mut self) {
            self.0.forget_movie_files();
        }
        #[wasm_bindgen(js_name=setViewport)]
        pub fn set_viewport(&mut self, width: u32, height: u32, dark: bool) -> Result<(), JsError> {
            self.0.set_viewport(width, height, dark).map_err(|e| JsError::new(&e))
        }
        #[wasm_bindgen(js_name=renderPng)]
        pub fn render_png(&self) -> Result<Vec<u8>, JsError> {
            self.0.render_png().map_err(|e| JsError::new(&e))
        }
        #[wasm_bindgen(js_name=moviePictures)]
        pub fn movie_pictures(&self) -> Result<u32, JsError> {
            self.0.movie_pictures().map_err(|e| JsError::new(&e))
        }
        #[wasm_bindgen(js_name=elementAt)]
        pub fn element_at(&self, x: f64, y: f64) -> Result<Option<String>, JsError> {
            self.0.element_at(x, y).map_err(|e| JsError::new(&e))
        }

        /// Opens a file with the KDM state the host stored for it (engine contract 2).
        /// `file_unchanged` comes with a file the host read, and says whether it is as it was when
        /// the KDM state was stored; without it there is no file.
        #[wasm_bindgen(js_name=openWithKdmState)]
        pub fn open_with_kdm_state(
            name: &str,
            bytes: &[u8],
            snapshot: &[u8],
            blobs: &[u8],
            file_unchanged: Option<bool>,
        ) -> Result<WebDocument, JsError> {
            let open =
                if file_unchanged == Some(false) { crate::HtmlDocument::open_file_with_kdm_state } else { crate::HtmlDocument::open_with_kdm_state };
            let page = open(name, bytes, snapshot, blobs).or_else(|error| match file_unchanged {
                // An empty file whose stored state is damaged is an empty page.
                Some(_) if bytes.is_empty() => crate::HtmlDocument::open_file_with_kdm_state(name, bytes, snapshot, blobs),
                _ => Err(error),
            });
            page.map(WebDocument).map_err(|e| JsError::new(&e))
        }
        #[wasm_bindgen(getter, js_name=hasKdmState)]
        pub fn has_kdm_state(&self) -> bool {
            true
        }
        #[wasm_bindgen(getter, js_name=docId)]
        pub fn doc_id(&self) -> String {
            self.0.doc_id()
        }
        pub fn blobs(&self) -> Vec<u8> {
            self.0.blobs()
        }
        #[wasm_bindgen(js_name=blobsSince)]
        pub fn blobs_since(&self, _since: &[u8]) -> Vec<u8> {
            self.0.blobs()
        }
        #[wasm_bindgen(js_name=addBlobs)]
        pub fn add_blobs(&mut self, bytes: &[u8]) -> Result<(), JsError> {
            self.0.add_blobs(bytes).map_err(|e| JsError::new(&e))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_command_says_what_it_does() -> Result<(), String> {
        let doc = HtmlDocument::create("page.html", 320, 240)?;
        kition_kit::testing::check_commands(&doc.commands(), &[]).map_err(|problems| problems.join("\n"))
    }

    #[test]
    fn script_state_survives_frames_without_changing_saved_source() -> Result<(), String> {
        let source = b"<!doctype html><style>body{margin:0}div{width:64px;height:64px;background:red}</style><div></div><script>let n=0;document.querySelector('div').onclick=()=>{n++;document.querySelector('div').style.background=n===2?'#5645d4':'blue'}</script>";
        let mut doc = HtmlDocument::open("script.html", source)?;
        doc.execute("preview.click", json!({"x":4,"y":4}))?;
        doc.render(0.0, 0.0, 2.0, 32, 32)?;
        doc.execute("preview.click", json!({"x":4,"y":4}))?;
        assert_eq!(&doc.render(0.0, 0.0, 1.0, 32, 32)?[..4], &[86, 69, 212, 255]);
        assert_eq!(doc.save(None)?, source);
        assert!(!doc.dirty());
        assert_eq!(doc.revision(), 0);
        Ok(())
    }

    #[test]
    fn source_editing_can_clear_and_replace_a_document() -> Result<(), String> {
        let mut doc = HtmlDocument::open("PAGE.HTML", b"<p>Original</p>")?;
        doc.execute("file.setSource", json!({"source": ""}))?;
        assert_eq!(doc.save(Some("PAGE.HTML"))?, b"");
        doc.execute("file.setSource", json!({"source": "<p>Replacement HTML</p>"}))?;
        assert_eq!(doc.save(Some("PAGE.HTM"))?, b"<p>Replacement HTML</p>");
        doc.execute("edit.undo", json!({}))?;
        assert_eq!(doc.save(None)?, b"");
        doc.execute("edit.undo", json!({}))?;
        assert_eq!(doc.save(None)?, b"<p>Original</p>");
        Ok(())
    }

    #[test]
    fn keeps_the_kit_document_contract() -> Result<(), String> {
        kition_kit::testing::check_contract::<HtmlDocument>(
            b"<!doctype html><style>body{margin:0;background:white}</style><div></div>",
            "fixture.html",
            |doc| {
                doc.execute("file.setSource", json!({"source":"<!doctype html><style>body{margin:0;background:#5645d4}</style><div></div>"}))
                    .map(|_| ())
            },
        )
    }
    #[test]
    fn sdk_and_native_defaults_render_text_identically() -> Result<(), String> {
        let source = "<!doctype html><style>body{margin:0;background:white;color:black;font:24px/32px Inter}</style>Shared default text";
        let mut doc = HtmlDocument::open("text.html", source.as_bytes())?;
        doc.set_viewport(300, 64, false)?;
        let native = kition_html_engine::render(source, Resources::new(), &RenderOptions { width: 300, height: 64, ..Default::default() })?;
        assert_eq!(doc.render_png()?, native.png()?);
        assert!(native.rgba.as_chunks::<4>().0.iter().filter(|pixel| pixel[0] < 200).count() > 300);
        assert!(native.diagnostics.is_empty());
        Ok(())
    }
    #[test]
    fn saved_bytes_and_new_edits_have_distinct_dirty_states() -> Result<(), String> {
        let mut doc = HtmlDocument::open("fixture.html", b"<div>One</div>")?;
        doc.execute("file.setSource", json!({"source":"<div>Two</div>"}))?;
        doc.save(None)?;
        doc.execute("file.setSource", json!({"source":"<div>Three</div>"}))?;
        doc.mark_saved();
        assert!(doc.dirty());
        doc.execute("edit.undo", json!({}))?;
        assert!(!doc.dirty());
        doc.execute("edit.redo", json!({}))?;
        assert!(doc.dirty());
        Ok(())
    }
}
