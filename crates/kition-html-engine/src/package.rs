//! The fonts the kit brings as files (Kition platform E9c, `kit.json` `resources`): Inter, which every
//! page needs, Droid Sans Fallback for Chinese and Japanese and Nanum Gothic for Korean, 5.8 MB
//! together. The engine knows which characters each has before it has it, and asks for Inter and for
//! the file of the first that has what a page's text needs ([`wanted`]). A page is laid out again once
//! it came, or its text set in it as it is ([`crate::Session::add_fonts`]).

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use blitz_dom::{PictureFamilies, PictureText};
use kition_fontbook::kition_fonts::{DROID_SANS_FALLBACK_FULL, INTER_VARIABLE, NANUM_GOTHIC_REGULAR};
use kition_fontbook::{Package, PackagedFont};

use crate::{FONTS_GENERATION, PageFont, read_font};

/// In the order a character looks for its face ([`crate::font_context`]).
static PACKAGE: [&PackagedFont; 3] = [&INTER_VARIABLE, &DROID_SANS_FALLBACK_FULL, &NANUM_GOTHIC_REGULAR];
/// Inter's place in [`PACKAGE`].
const INTER: usize = 0;
static STATE: Mutex<State> = Mutex::new(State::new());
/// Whether the process asks for them ([`fonts_from_package`]).
static IN_USE: AtomicBool = AtomicBool::new(cfg!(target_arch = "wasm32"));

struct State {
    files: Package,
    /// The files that came, each at its font's place.
    came: [Option<Arc<Vec<u8>>>; 3],
}

impl State {
    /// Every file still to come.
    const fn new() -> Self {
        Self { files: Package::new(&PACKAGE), came: [None, None, None] }
    }
}

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The fonts whose files came besides Inter's, in their order, whichever came first.
pub(crate) fn came() -> Vec<PageFont> {
    fonts_that_came().into_iter().filter(|font| font.of_kit != Some(INTER_VARIABLE.family)).collect()
}

/// Inter, once its file came.
pub(crate) fn inter() -> Option<PageFont> {
    fonts_that_came().into_iter().find(|font| font.of_kit == Some(INTER_VARIABLE.family))
}

fn fonts_that_came() -> Vec<PageFont> {
    let came = |(font, file): (&&PackagedFont, &Option<Arc<Vec<u8>>>)| file.clone().map(|bytes| PageFont { bytes, of_kit: Some(font.family) });
    PACKAGE.iter().zip(&state().came).filter_map(came).collect()
}

/// Which files of the package came, each at its font's place in [`PACKAGE`].
pub(crate) type Here = [bool; 3];

pub(crate) fn here() -> Here {
    state().came.each_ref().map(Option::is_some)
}

/// Whether any of `text`, that of a page's pictures, would be drawn in a font that came between
/// `before` and `now`: a character is drawn in the first that has it, a box for one that none has in
/// Inter, and one the text names draws what it has. What a font of the page's own draws takes only one
/// the text names before it.
pub(crate) fn draws(before: Here, now: Here, text: &PictureText) -> bool {
    let came = PACKAGE.iter().zip(before.into_iter().zip(now));
    let new: Vec<_> = came.filter(|(_, (before, now))| *now && !before).map(|(font, _)| *font).collect();
    let in_new = |families: &PictureFamilies, ch: char| {
        let first = PACKAGE.iter().find(|font| font.covers(ch)).map_or(INTER_VARIABLE.file, |font| font.file);
        let named = |font: &PackagedFont| font.covers(ch) && families.named.iter().any(|name| font.is_named(name));
        new.iter().any(|font| (families.falls_back && font.file == first) || named(font))
    };
    text.iter().any(|(families, characters)| characters.iter().any(|ch| in_new(families, *ch)))
}

/// The characters of `text` that a font of the package named `family` will have, whose file is asked
/// for and has not come.
pub(crate) fn will_have(family: &str, text: &BTreeSet<char>) -> BTreeSet<char> {
    let coming = wanted();
    let fonts: Vec<_> = PACKAGE.iter().filter(|font| font.is_named(family) && coming.iter().any(|file| file == font.file)).collect();
    text.iter().copied().filter(|ch| fonts.iter().any(|font| font.covers(*ch))).collect()
}

/// Whether a file of the package is still to come; false in a process that does not ask for them.
pub fn awaits() -> bool {
    IN_USE.load(Ordering::Relaxed) && state().files.fonts().any(|(_, _, to_come)| to_come)
}

/// Whether Inter is still to come: until then a page lacks every glyph, which says nothing of the
/// other files. It is drawn again with Inter, and what it lacks then is asked for.
pub(crate) fn awaits_inter() -> bool {
    IN_USE.load(Ordering::Relaxed) && state().files.fonts().any(|(at, _, to_come)| at == INTER && to_come)
}

/// The files of the package that have not come, by name: Inter's, and those that text needs.
pub fn wanted() -> Vec<String> {
    if !IN_USE.load(Ordering::Relaxed) {
        return Vec::new();
    }
    let mut state = state();
    state.files.want(INTER);
    state.files.wanted().into_iter().map(str::to_owned).collect()
}

/// Asks for the files the characters written in `source` (HTML, a style sheet, a script, an SVG) are
/// drawn with, for each the first face that has it. Answers whether it holds any that Inter lacks.
pub fn want_for(source: &str) -> bool {
    if !awaits() {
        return false;
    }
    let mut state = state();
    let beyond_inter = characters(source).into_iter().filter(|ch| !INTER_VARIABLE.covers(*ch));
    beyond_inter.fold(false, |_, ch| {
        if let Some(at) = PACKAGE.iter().position(|font| font.covers(ch)) {
            state.files.want(at);
        }
        true
    })
}

/// Asks for every file of the package: for text whose characters are not known when it is drawn, as a
/// script writes on a canvas or in a field.
pub(crate) fn want_all() {
    if awaits() {
        let mut state = state();
        (0..PACKAGE.len()).for_each(|at| state.files.want(at));
    }
}

/// Adds a file of the package; `bytes` is empty when it could not be read, and the engine does
/// without it then. Answers how many faces it added.
pub fn add(file: &str, bytes: &[u8]) -> usize {
    let mut state = state();
    let Some(at) = state.files.settle(file) else { return 0 };
    let Some((bytes, faces)) = read_font(bytes) else { return 0 };
    if let Some(place) = state.came.get_mut(at) {
        *place = Some(Arc::new(bytes));
    }
    FONTS_GENERATION.fetch_add(1, Ordering::SeqCst);
    faces
}

/// Has this process draw with the kit's fonts, their files still to come: what a page does by itself,
/// and `kition-html` before it draws. Without it a process has the faces it is given ([`add`],
/// [`crate::add_font`]) and asks for none.
pub fn fonts_from_package() {
    *state() = State::new();
    IN_USE.store(true, Ordering::Relaxed);
    FONTS_GENERATION.fetch_add(1, Ordering::SeqCst);
}

/// The characters beyond ASCII that `source` holds, or writes as a reference (`&#20013;`,
/// `&#x4e2d;`) or as an escape of a script or a style sheet (`\u4e2d`, `\u{4e2d}`, `\4e2d`).
fn characters(source: &str) -> BTreeSet<char> {
    let mut found = BTreeSet::new();
    let written = |digits: &str, radix: u32| {
        let end = digits.find(|ch: char| !ch.is_digit(radix)).unwrap_or(digits.len()).min(8);
        digits.get(..end).and_then(|digits| u32::from_str_radix(digits, radix).ok()).and_then(char::from_u32)
    };
    for (at, ch) in source.char_indices() {
        let after = |skip: usize| source.get(at + skip..).unwrap_or_default();
        let named = match ch {
            _ if !ch.is_ascii() => Some(ch),
            '&' if after(1).starts_with("#x") || after(1).starts_with("#X") => written(after(3), 16),
            '&' if after(1).starts_with('#') => written(after(2), 10),
            '\\' if after(1).starts_with("u{") => written(after(3), 16),
            // A script's escape has four digits, whatever follows them.
            '\\' if after(1).starts_with('u') => source.get(at + 2..at + 6).and_then(|digits| written(digits, 16)),
            // A style sheet's has six at most.
            '\\' => written(source.get(at + 1..at + 7).unwrap_or(after(1)), 16),
            _ => None,
        };
        found.extend(named.filter(|ch| !ch.is_ascii()));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::characters;

    #[test]
    fn a_character_is_found_however_the_source_writes_it() {
        let found = |source: &str| characters(source).into_iter().collect::<String>();
        assert_eq!(found("<p>a \u{4e2d}</p>"), "\u{4e2d}");
        assert_eq!(found("&#x4e2d; &#20013; &amp; &#65; &#;"), "\u{4e2d}");
        assert_eq!(found(r"'\u4e2d1' '\u{6587}'"), "\u{4e2d}\u{6587}");
        assert_eq!(found(r"li::before{content:'\4e2d'} \n \"), "\u{4e2d}");
        assert_eq!(found("plain & simple \\ &#xffffffffff;"), "");
    }
}
