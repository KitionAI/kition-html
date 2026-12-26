//! The fonts installed where the host runs, which it lends (Kition platform E9b): the engine never
//! looks for one itself. A lent font draws only the text of a page that names its family, in any of
//! the font's languages. The page's own fonts (`@font-face`, the font files it brings) go before it,
//! and it goes before a font of the kit with the same name. A character no named font has is drawn
//! with one of the kit's, so a page looks the same whatever was open before it.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use blitz_dom::util::NAMED_ONLY;
use kition_fontbook::{Face, Family, Fontbook};
use parley::fontique::Blob;
use usvg::fontdb;

/// The faces lent and the families that can be, for the life of the process.
static BOOK: Fontbook = Fontbook::new();
static STATE: Mutex<State> = Mutex::new(State { faces: Vec::new(), asked: BTreeSet::new() });
/// How many times faces came.
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// A font to ask the host for: its family as the page names it, the weight, and whether it is italic.
pub type Use = (String, u16, bool);

struct State {
    /// The faces of [`BOOK`], in its order.
    faces: Vec<LentFace>,
    /// What the host was asked for.
    asked: BTreeSet<Use>,
}

struct LentFace {
    face: &'static Face,
    /// The names of its family, in every language it has.
    names: Vec<String>,
    /// A font file with this face alone: the layout takes every face of a file.
    file: Blob<u8>,
}

/// Text of a page set in families it names, a generic family among them
/// ([`crate::Session::page_text`]).
pub struct PageText {
    /// The families in the order they are tried.
    pub(crate) families: Vec<PageFamily>,
    pub(crate) weight: u16,
    pub(crate) italic: bool,
    /// The characters set so.
    pub(crate) text: BTreeSet<char>,
}

pub(crate) struct PageFamily {
    pub name: String,
    /// The page brings a font of that name itself, or it is a generic family: none is asked for.
    pub own: bool,
    /// The characters of the text that the page's or the kit's fonts of that name have.
    pub has: BTreeSet<char>,
}

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The names `face` has for its family, each once whatever its case.
fn names(face: &Face) -> Vec<String> {
    /// The name table's entries for a family (the legacy name) and for a typographic family.
    const FAMILY: [u16; 2] = [1, 16];
    let mut names = vec![face.family().to_owned()];
    for name in face.parsed().names().into_iter().filter(|name| FAMILY.contains(&name.name_id)) {
        let Some(name) = name.to_string() else { continue };
        let name = name.trim();
        if !name.is_empty() && !names.iter().any(|known| known.to_lowercase() == name.to_lowercase()) {
            names.push(name.to_owned());
        }
    }
    names
}

/// The font at `index` of the collection `data` as a font file of its own.
fn alone(data: &[u8], index: u32) -> Option<Vec<u8>> {
    let place = |at: usize| usize::try_from(u32::from_be_bytes(data.get(at..at.checked_add(4)?)?.try_into().ok()?)).ok();
    let start = place(12 + usize::try_from(index).ok()?.checked_mul(4)?)?;
    let tables = usize::from(u16::from_be_bytes(data.get(start.checked_add(4)?..start.checked_add(6)?)?.try_into().ok()?));
    let mut font = data.get(start..start.checked_add(12 + tables * 16)?)?.to_vec();
    for record in (0..tables).map(|table| 12 + table * 16) {
        // A record: the table's tag, checksum, offset and length.
        let (from, length) = (place(start + record + 8)?, place(start + record + 12)?);
        let at = u32::try_from(font.len()).ok()?;
        font.get_mut(record + 8..record + 12)?.copy_from_slice(&at.to_be_bytes());
        // A table that is cut short is as short here.
        font.extend_from_slice(data.get(from..from.saturating_add(length).min(data.len())).unwrap_or_default());
        font.resize(font.len().next_multiple_of(4), 0);
    }
    Some(font)
}

impl LentFace {
    fn new(face: &'static Face) -> Self {
        let file = if face.data().starts_with(b"ttcf") {
            Blob::from(alone(face.data(), face.index()).unwrap_or_default())
        } else {
            Blob::new(Arc::new(face.data()))
        };
        Self { face, names: names(face), file }
    }
}

/// Adds the font files the host lent, each with the indices of its faces to add (every one when it
/// lists none), all at once. Answers how many faces were new.
pub fn add(files: Vec<(Vec<u8>, Vec<u32>)>) -> usize {
    let mut state = state();
    let added = BOOK.lend(files);
    if added > 0 {
        let known = state.faces.len();
        state.faces.extend(BOOK.faces().into_iter().skip(known).map(LentFace::new));
        GENERATION.fetch_add(1, Ordering::SeqCst);
    }
    added
}

/// Changes whenever faces came.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::SeqCst)
}

/// The families the host can lend, each with its name in the person's language when it has one.
pub fn set_lendable(families: impl IntoIterator<Item = (String, Option<String>)>) {
    BOOK.set_lendable(families.into_iter().map(|(name, local_name)| Family { name, local_name }).collect());
}

/// Whether the host said it can lend any family.
pub fn can_lend_any() -> bool {
    !BOOK.lendable().is_empty()
}

/// Whether a font of `family` was lent.
pub(crate) fn has(family: &str) -> bool {
    state().faces.iter().any(|lent| lent.face.is_named(family))
}

/// The font files lent, each under every name of its family.
pub(crate) fn fonts() -> Vec<(String, Blob<u8>)> {
    state().faces.iter().flat_map(|lent| lent.names.iter().map(move |name| (name.clone(), lent.file.clone()))).collect()
}

/// Adds them to the fonts SVG text draws with, for the text that names them; a name a font there
/// has stays that font's. The names there are in lower case.
pub(crate) fn add_to_svg(fonts: &mut fontdb::Database) {
    const LANGUAGE: fontdb::Language = fontdb::Language::English_UnitedStates;
    let taken: BTreeSet<String> = fonts.faces().flat_map(|face| &face.families).map(|(name, _)| name.clone()).collect();
    for lent in &state().faces {
        let names = lent.names.iter().map(|name| name.to_lowercase()).filter(|name| !taken.contains(name));
        let mut families: Vec<_> = names.map(|name| (name, LANGUAGE)).collect();
        if families.is_empty() {
            continue;
        }
        families.push((NAMED_ONLY.to_owned(), LANGUAGE));
        let mut alone = fontdb::Database::new();
        alone.load_font_source(fontdb::Source::Binary(Arc::new(lent.file.clone())));
        for face in alone.faces() {
            fonts.push_face_info(fontdb::FaceInfo { families: families.clone(), ..face.clone() });
        }
    }
}

/// The fonts to ask the host for, for `texts`: of the families a text names, those the host can
/// lend, one after another, until no character of it lacks a font. The one after a family is asked
/// for once the host answered for that family, so a page that names five fonts for one text does not
/// have all five read.
pub fn wanted(texts: &[PageText]) -> Vec<Use> {
    ask(texts, false)
}

/// The same for text that is drawn before the host can be asked again: the ones after a family are
/// asked for with it, while nobody knows which characters it has.
pub fn wanted_at_once(texts: &[PageText]) -> Vec<Use> {
    ask(texts, true)
}

fn ask(texts: &[PageText], at_once: bool) -> Vec<Use> {
    let mut state = state();
    let mut wanted = Vec::new();
    for set in texts {
        let mut lacking = set.text.clone();
        for family in &set.families {
            if lacking.is_empty() {
                break;
            }
            if family.own || !BOOK.can_lend(&family.name) {
                lacking.retain(|ch| !family.has.contains(ch));
                continue;
            }
            let font = (family.name.clone(), set.weight, set.italic);
            let answered = !state.asked.insert(font.clone());
            if !wanted.contains(&font) {
                wanted.push(font);
            }
            let faces: Vec<_> = state.faces.iter().map(|lent| lent.face).filter(|face| face.is_named(&family.name)).collect();
            if !faces.is_empty() {
                lacking.retain(|ch| !faces.iter().any(|face| face.covers(*ch)));
            } else if answered || at_once {
                // The host has none after all: the text is drawn without it.
                lacking.retain(|ch| !family.has.contains(ch));
            } else {
                break;
            }
        }
    }
    wanted
}
