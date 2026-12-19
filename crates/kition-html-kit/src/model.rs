//! The HTML kit's document on the Kit Data Model: schema `kit.html` v1 (`model/schema.json`).
//!
//! A page is one `Page` object whose `source` text is the whole HTML file. The file is the text:
//! export writes the stored characters back, nothing is regenerated from a parse, so a round trip
//! is byte-identical by construction (a byte order mark and CRLF line ends included).

use std::collections::BTreeSet;
use std::sync::{Arc, OnceLock};

use kition_kit::kdm::{ActorId, DocId, KdmState, ObjectId, Origin, Schema, Tx};
use kition_kit::session::{BlobSink, BlobSource, Damage, KitError, KitModel, Result, TextEdit, diff_text};

/// The kit id the schema names.
pub const KIT: &str = "kit.html";
/// The root type and its one field.
pub const PAGE: &str = "Page";
pub const SOURCE: &str = "source";

const SCHEMA: &str = include_str!("../model/schema.json");

/// The `Page` object's id: one per document, written by the KDM state that creates it, so every
/// reader finds it without an index.
pub fn root_id() -> ObjectId {
    ObjectId::from_string("page")
}

/// The kit's schema.
pub fn schema() -> Arc<Schema> {
    static PARSED: OnceLock<Arc<Schema>> = OnceLock::new();
    PARSED
        .get_or_init(|| {
            #[allow(clippy::expect_used)]
            Arc::new(Schema::parse(SCHEMA).expect("model/schema.json is a fixed, tested file"))
        })
        .clone()
}

/// The materialised view: the page's HTML source.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HtmlModel {
    source: String,
}

impl HtmlModel {
    /// The HTML source as the KDM state holds it.
    pub fn source(&self) -> &str {
        &self.source
    }

    fn read(kdm_state: &KdmState) -> Result<Self> {
        Ok(Self { source: kdm_state.text(&root_id(), SOURCE)? })
    }
}

/// The largest page the kit opens or keeps: 8 MiB of markup. A real web page of a few megabytes
/// opens and renders well within the platform's three-second budget for a large file in the
/// release engine; a page of 12 MB takes longer than that.
pub const MAX_SOURCE_BYTES: usize = 8 * 1024 * 1024;

/// Why `source` cannot be a page: too large, not markup, or control characters. A page over
/// [`MAX_SOURCE_BYTES`] is refused with the `too-large:` reason, so a host can say so plainly
/// instead of calling the file damaged.
pub fn validate_source(source: &str) -> std::result::Result<(), String> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err(format!(
            "too-large: the page is {:.1} MB; the HTML kit opens pages of at most {} MB",
            source.len() as f64 / (1024.0 * 1024.0),
            MAX_SOURCE_BYTES / (1024 * 1024)
        ));
    }
    let markup = source.trim_start_matches('\u{feff}').trim_start();
    if !markup.is_empty() && !markup.starts_with('<') {
        return Err("expected HTML markup or an empty document".into());
    }
    if source.chars().any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t')) {
        return Err("HTML contains unsupported control characters".into());
    }
    Ok(())
}

/// A new page KDM state holding `source`, written in the creating commit (not an undo step).
pub fn create_kdm_state(source: &str, actor: ActorId, origin: &Origin) -> Result<KdmState> {
    let (kdm_state, ()) = KdmState::create_with(schema(), DocId::new(), actor, origin, |tx| {
        tx.create_with_id(PAGE, &root_id(), serde_json::Map::new())?;
        if !source.is_empty() {
            tx.text_insert(&root_id(), SOURCE, 0, source)?;
        }
        Ok(())
    })?;
    Ok(kdm_state)
}

/// Writes the difference from `current` to `target` as small text edits, so concurrent edits to
/// other parts of the page survive. Answers whether the source changed.
///
/// The threads on a range of the source follow the edits in the same transaction
/// ([`crate::comments::follow_source`]), so an undo takes both back.
pub fn write_source(tx: &mut Tx<'_>, current: &str, target: &str) -> Result<bool> {
    let edits = source_edits(current, target);
    crate::comments::follow_source(tx, &edits)?;
    for edit in edits.iter().rev() {
        if edit.delete > 0 {
            tx.text_delete(&root_id(), SOURCE, edit.index, edit.delete)?;
        }
        if !edit.insert.is_empty() {
            tx.text_insert(&root_id(), SOURCE, edit.index, &edit.insert)?;
        }
    }
    Ok(!edits.is_empty())
}

/// Adjacent tags can share a prefix. When a complete span of markup was inserted or
/// removed, keep the opening delimiter of the surviving tag with that tag. Both spans
/// yield the same file, but only this one preserves its boundary for concurrent typing.
fn source_edits(old: &str, new: &str) -> Vec<TextEdit> {
    let mut edits = diff_text(old, new);
    let [edit] = edits.as_mut_slice() else { return edits };
    let (short, long) = if edit.delete == 0 {
        (old, new)
    } else if edit.insert.is_empty() {
        (new, old)
    } else {
        return edits;
    };
    let at = short.char_indices().nth(edit.index).map_or(short.len(), |(at, _)| at);
    if let Some(start) = short[..at].rfind(['<', '>']).filter(|&start| short.as_bytes()[start] == b'<') {
        let end = start + long.len() - short.len();
        if long.get(end..) == Some(&short[start..]) && long[..end].ends_with('>') {
            edit.index -= short[start..at].chars().count();
            if edit.delete == 0 {
                edit.insert = long[start..end].to_owned();
            }
        }
    }
    edits
}

/// Project queued input onto an already updated source. Both edit lists count characters of
/// the text the field displayed. Keep insertions from each writer, with agreed insertions
/// first at ties, and omit original characters deleted on either side.
pub(crate) fn merge_input(base: &str, current: &str, typed: &str) -> String {
    let mut remote = source_edits(base, current).into_iter().peekable();
    let mut local = source_edits(base, typed).into_iter().peekable();
    let mut deleted_until = 0;
    let mut result = String::with_capacity(current.len());
    // The extra boundary allows insertions just past the last source character.
    for (index, original) in base.chars().map(Some).chain([None]).enumerate() {
        for edits in [&mut remote, &mut local] {
            if let Some(edit) = edits.next_if(|edit| edit.index == index) {
                result.push_str(&edit.insert);
                deleted_until = deleted_until.max(index + edit.delete);
            }
        }
        if let Some(ch) = original.filter(|_| index >= deleted_until) {
            result.push(ch);
        }
    }
    result
}

impl KitModel for HtmlModel {
    fn schema() -> Arc<Schema> {
        schema()
    }

    fn load(kdm_state: &KdmState, _blobs: &dyn BlobSource) -> Result<Self> {
        Self::read(kdm_state)
    }

    fn apply(&mut self, kdm_state: &KdmState, _changed: &BTreeSet<ObjectId>, _blobs: &dyn BlobSource) -> Result<Damage> {
        *self = Self::read(kdm_state)?;
        Ok(Damage::Full)
    }

    /// One text field: nothing a merge can leave inconsistent.
    fn validate(_tx: &mut Tx<'_>, _changed: &BTreeSet<ObjectId>) -> Result<bool> {
        Ok(false)
    }

    /// A new page from an HTML file: UTF-8 markup of at most [`MAX_SOURCE_BYTES`].
    fn import(_name: &str, bytes: &[u8], _blobs: &mut dyn BlobSink, actor: ActorId) -> Result<KdmState> {
        let source = std::str::from_utf8(bytes).map_err(|_| KitError::new("HTML must be UTF-8"))?;
        validate_source(source).map_err(KitError::new)?;
        create_kdm_state(source, actor, &Origin::system("import"))
    }

    fn export(&self, _kdm_state: &KdmState, _name: &str, _blobs: &dyn BlobSource) -> Result<Vec<u8>> {
        Ok(self.source.as_bytes().to_vec())
    }
}
