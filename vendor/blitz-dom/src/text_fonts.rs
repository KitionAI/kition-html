//! The fonts the text of a document names, for a host that gives the document the fonts it asks
//! for, whose the fonts it has are, and those that come after it was laid out.

use std::collections::{BTreeMap, BTreeSet, HashSet};
#[cfg(feature = "svg")]
use std::sync::Arc;

use parley::fontique::{
    Blob, Collection, CollectionOptions, FamilyId, FontInfoOverride, FontStyle, FontWeight,
    FontWidth, GenericFamily, QueryFamily, SourceKind,
};
use parley::{FontContext, FontFamilyName};

use crate::net::FontFaceOverrides;
use crate::node::{ElementData, Node, NodeFlags, SpecialElementData};
use crate::stylo_device::DeviceChanges;
use crate::stylo_to_parley::{self, stylo};
use crate::{BaseDocument, Document as _};

/// A family of a text: one it names, or a generic family by its CSS name, which the document's own
/// fonts serve.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TextFamily {
    Named(String),
    Generic(String),
}

/// Text set in named families: the families in the order they are tried, to the last it names, and
/// the characters set so.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextFont {
    pub families: Vec<TextFamily>,
    pub weight: u16,
    pub italic: bool,
    pub text: BTreeSet<char>,
}

/// How text is set: its families as in [`TextFont`], its weight, and whether it is italic.
type Way = (Vec<TextFamily>, u16, bool);

/// The way text in `families` is set; none when it names no family.
fn way<'a>(
    families: impl IntoIterator<Item = QueryFamily<'a>>,
    weight: f32,
    italic: bool,
) -> Option<Way> {
    let families = families.into_iter().filter_map(|family| match family {
        QueryFamily::Named(name) => Some(TextFamily::Named(name.to_owned())),
        QueryFamily::Generic(generic) => Some(TextFamily::Generic(generic.to_string())),
        QueryFamily::Id(_) => None,
    });
    let mut families: Vec<_> = families.collect();
    let named = |family: &TextFamily| matches!(family, TextFamily::Named(_));
    families.truncate(families.iter().rposition(named)? + 1);
    Some((families, weight.round() as u16, italic))
}

/// The characters of each way text is set.
#[derive(Clone, Debug, Default)]
pub(crate) struct TextFonts {
    text: BTreeMap<Way, BTreeSet<char>>,
    /// The ways of text that is part of a picture: of an SVG image, or what a script wrote on a
    /// canvas. A picture keeps the fonts it was drawn with.
    pictures: BTreeSet<Way>,
    /// The characters of that text, by the families it could still be set in.
    pictured: PictureText,
    /// Whether an SVG image has text that found no font at all: its characters are not known.
    unset: bool,
}

/// The characters of the text of a document's pictures, by the families it could be set in once
/// they come.
pub type PictureText = BTreeMap<PictureFamilies, BTreeSet<char>>;

/// The families a font that comes may set text of a picture in.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PictureFamilies {
    /// The ones the text names, generic ones left out: those before the document's own font that
    /// draws it, or all of them when none does.
    pub named: Vec<String>,
    /// Whether no font of the document's own draws it: it is set in the fonts behind every text
    /// then, unless one it names has it.
    pub falls_back: bool,
}

impl TextFonts {
    fn add(&mut self, way: Option<Way>, text: &str) {
        if let Some(way) = way {
            let set = self.text.entry(way).or_default();
            set.extend(text.chars().filter(|ch| is_drawn(*ch)));
        }
    }

    /// Text of a picture. `own` says at which of its families a font of the document's own draws a
    /// character.
    fn add_pictured(&mut self, way: Option<Way>, text: &str, own: &BTreeMap<char, usize>) {
        let families = way.as_ref().map(|(families, ..)| families.as_slice());
        let families = families.unwrap_or_default();
        let mut places: BTreeMap<Option<usize>, BTreeSet<char>> = BTreeMap::new();
        for ch in text.chars().filter(|ch| is_drawn(*ch)) {
            places.entry(own.get(&ch).copied()).or_default().insert(ch);
        }
        for (place, characters) in places {
            let before = families.iter().take(place.unwrap_or(families.len()));
            let named = before.filter_map(|family| match family {
                TextFamily::Named(name) => Some(name.clone()),
                TextFamily::Generic(_) => None,
            });
            let families = PictureFamilies {
                named: named.collect(),
                falls_back: place.is_none(),
            };
            self.pictured
                .entry(families)
                .or_default()
                .extend(characters);
        }
        self.pictures.extend(way.clone());
        self.add(way, text);
    }

    /// Text set in the font the styles of `node` say.
    fn add_styled(&mut self, node: &Node, text: &str) {
        let Some(styles) = node.primary_styles() else {
            return;
        };
        let font = styles.get_font();
        let families = font.font_family.families.iter();
        let way = way(
            families.map(stylo_to_parley::query_font_family),
            font.font_weight.value(),
            font.font_style != stylo::FontStyle::NORMAL,
        );
        self.add(way, text);
    }

    #[cfg(feature = "svg")]
    fn add_svg(&mut self, group: &usvg::Group) {
        for node in group.children() {
            match node {
                usvg::Node::Group(group) => self.add_svg(group),
                usvg::Node::Text(text) => {
                    for chunk in text.chunks() {
                        for span in chunk.spans() {
                            let font = span.font();
                            let families = font.families().iter().map(|family| match family {
                                usvg::FontFamily::Named(name) => QueryFamily::Named(name),
                                // One without a face of its own is the sans-serif there.
                                _ => QueryFamily::Generic(GenericFamily::SansSerif),
                            });
                            let italic = font.style() != usvg::FontStyle::Normal;
                            let text = chunk.text().get(span.start()..span.end());
                            self.add_pictured(
                                way(families, f32::from(font.weight()), italic),
                                text.unwrap_or_default(),
                                // An image has none of the document's own fonts.
                                &BTreeMap::new(),
                            );
                        }
                    }
                }
                _ => {}
            }
            // Patterns, masks, clip paths and images.
            node.subroots(|root| self.add_svg(root));
        }
    }

    #[cfg(feature = "svg")]
    fn add_image(&mut self, image: &crate::node::ImageData) {
        if let crate::node::ImageData::Svg(svg) = image {
            self.add_svg(svg.tree.root());
            self.unset |= svg.lacks_font;
        }
    }

    fn add_element(&mut self, node: &Node, element: &ElementData) {
        match &element.special_data {
            SpecialElementData::TextInput(input) => {
                self.add_styled(node, input.editor.raw_text());
            }
            // Its options are not displayed; the one chosen is drawn as the control's own text.
            SpecialElementData::Select(_) => self.add_styled(node, &node.text_content()),
            SpecialElementData::SubDocument(document) => document.inner().add_text_fonts(self),
            #[cfg(feature = "svg")]
            SpecialElementData::Image(image) => self.add_image(image),
            _ => {}
        }
        #[cfg(feature = "svg")]
        for images in [
            &element.background_images,
            &element.mask_images,
            &element.border_images,
        ] {
            for image in images.iter().flatten() {
                self.add_image(&image.image);
            }
        }
    }
}

fn slant(italic: bool) -> FontStyle {
    if italic {
        FontStyle::Italic
    } else {
        FontStyle::Normal
    }
}

/// Whether a font has to have `ch`: spaces and characters that only join or shape others draw nothing.
fn is_drawn(ch: char) -> bool {
    !ch.is_whitespace()
        && !ch.is_control()
        && !matches!(ch, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}')
}

impl BaseDocument {
    /// How the text of the document as it is laid out now is set: that of its elements, of its SVG
    /// images and of what its scripts wrote on a canvas. Text that is not displayed is not here.
    pub fn text_fonts(&self) -> Vec<TextFont> {
        let mut found = TextFonts::default();
        self.add_text_fonts(&mut found);
        found
            .text
            .into_iter()
            .map(|((families, weight, italic), text)| TextFont {
                families,
                weight,
                italic,
                text,
            })
            .collect()
    }

    fn add_text_fonts(&self, found: &mut TextFonts) {
        let in_document = |node: &Node| node.flags.contains(NodeFlags::IS_IN_DOCUMENT);
        for (_, node) in self.nodes.iter() {
            if let Some(element) = node.element_data() {
                if in_document(node) {
                    found.add_element(node, element);
                }
                continue;
            }
            // The text of a `::before` has no flag of its own.
            let parent = node.parent.and_then(|id| self.nodes.get(id));
            let (Some(text), Some(parent)) =
                (node.text_data(), parent.filter(|node| in_document(node)))
            else {
                continue;
            };
            let displayed = parent
                .primary_styles()
                .is_some_and(|styles| !styles.get_box().display.is_none());
            // The text of an SVG image is set by the image, without the document's styles.
            let in_svg = parent
                .element_data()
                .is_some_and(|element| &*element.name.ns == "http://www.w3.org/2000/svg");
            if displayed && !in_svg {
                found.add_styled(parent, &text.content);
            }
        }
        let canvas = self.canvas_fonts.lock().unwrap();
        for (way, text) in &canvas.text {
            found.text.entry(way.clone()).or_default().extend(text);
        }
        found.pictures.extend(canvas.pictures.iter().cloned());
        for (families, text) in &canvas.pictured {
            found
                .pictured
                .entry(families.clone())
                .or_default()
                .extend(text);
        }
    }

    /// The text of the document's SVG images and of what its scripts wrote on a canvas, that of its
    /// iframes too: it keeps the fonts it was drawn with, whatever font comes later. `None` when an
    /// SVG image has text that found no font at all, which is not known then.
    pub fn picture_text(&self) -> Option<PictureText> {
        let mut found = TextFonts::default();
        self.add_text_fonts(&mut found);
        (!found.unset).then_some(found.pictured)
    }

    /// Text a script wrote on a canvas, or measured there, in `families` (a CSS list).
    pub fn note_canvas_text(&self, families: &str, weight: f32, italic: bool, text: &str) {
        let families: Vec<_> = FontFamilyName::parse_css_list(families)
            .map_while(Result::ok)
            .collect();
        let families = families.iter().map(|family| match family {
            FontFamilyName::Named(name) => QueryFamily::Named(name),
            FontFamilyName::Generic(generic) => QueryFamily::Generic(*generic),
        });
        let way = way(families, weight, italic);
        let own = way
            .as_ref()
            .map(|way| self.drawn_in_own(way, text))
            .unwrap_or_default();
        let mut canvas = self.canvas_fonts.lock().unwrap();
        canvas.add_pictured(way, text, &own);
    }

    /// The characters of `text`, set in `way`, that a font of the document's own or of the computer
    /// draws, each with the place of that font's family: no font of the host that comes later goes
    /// before it, but one of a family named earlier. Behind a generic family none is looked for.
    fn drawn_in_own(&self, (families, weight, italic): &Way, text: &str) -> BTreeMap<char, usize> {
        let mut drawn = BTreeMap::new();
        let mut font_ctx = self.font_ctx.lock().unwrap();
        for (place, family) in families.iter().enumerate() {
            let TextFamily::Named(name) = family else {
                break;
            };
            let family = font_ctx.collection.family_by_name(name);
            let Some(family) = family.filter(|it| !self.font_owners.host.contains(&it.id())) else {
                continue;
            };
            let weight = FontWeight::new(f32::from(*weight));
            let font = family.match_font(FontWidth::NORMAL, slant(*italic), weight, true);
            let Some((font, file)) = font.and_then(|font| Some((font, font.load(None)?))) else {
                continue;
            };
            let Some(characters) = font.charmap_index().charmap(file.data()) else {
                continue;
            };
            for ch in text.chars().filter(|ch| is_drawn(*ch)) {
                if characters.map(ch).is_some_and(|glyph| glyph != 0) {
                    drawn.entry(ch).or_insert(place);
                }
            }
        }
        drawn
    }

    /// Adds fonts of the computer, each under a name of its family: a font draws only text that
    /// names its family, and is the fallback of no script and no generic family. They go before the
    /// host's own fonts of that name ([`FontOwners::host`]) and behind the document's: a name one of
    /// those has stays its, and one it brings later (`@font-face`) takes the place of the computer's.
    /// A font added before is skipped. The document's iframes have them too.
    ///
    /// Answers whether the document shows them: not when text of an SVG image or on a canvas is to
    /// be set in one of them, since a picture keeps the fonts it was drawn with. Such a document has
    /// to be made again.
    pub fn add_lent_fonts(&mut self, fonts: &[(String, Blob<u8>)]) -> bool {
        let mut added = Vec::new();
        let mut font_ctx = self.font_ctx.lock().unwrap();
        let owners = &mut self.font_owners;
        for (name, font) in fonts {
            if let Some(family) = font_ctx.collection.family_by_name(name) {
                let has = family.fonts().iter().any(|known| {
                    matches!(known.source().kind(), SourceKind::Memory(data) if data == font)
                });
                if owners.host.remove(&family.id()) {
                    forget_family(&mut font_ctx, family.id());
                } else if has || !owners.lent.contains(&family.id()) {
                    continue;
                }
            }
            let named = FontInfoOverride {
                family_name: Some(name.as_str()),
                ..Default::default()
            };
            for (family, _) in font_ctx.collection.register_fonts(font.clone(), Some(named)) {
                owners.lent.insert(family);
                added.push(font.clone());
            }
        }
        drop(font_ctx);
        let mut shown = true;
        if !added.is_empty() {
            self.fonts_came();
            shown = !self.pictures_want(&added);
        }
        self.each_sub_document(|document| shown &= document.add_lent_fonts(fonts));
        shown
    }

    /// Gives the document the fonts of its host as they are now, in the place of those it was made
    /// with: `fonts`, of which `owners` says whose they are. The ones its style sheets brought
    /// (`@font-face`) stay its. Its text is set again, that of its iframes too, as if it had been made
    /// with them; an SVG image and a canvas keep the fonts they were drawn with
    /// ([`picture_text`](Self::picture_text)). The computer's are to be added again
    /// ([`add_lent_fonts`](Self::add_lent_fonts)).
    pub fn set_fonts(&mut self, fonts: &FontContext, owners: &FontOwners) {
        let mut now = fonts.clone();
        let own = std::mem::take(&mut self.font_owners).own;
        self.font_owners = owners.clone();
        for (font, face) in own {
            self.font_owners.add_own(&mut now, font, face);
        }
        *self.font_ctx.lock().unwrap() = now;
        self.fonts_came();
        self.each_sub_document(|document| document.set_fonts(fonts, owners));
    }

    /// The fonts the text of SVG images is drawn with from now on
    /// ([`DocumentConfig::svg_fonts`](crate::DocumentConfig::svg_fonts)).
    #[cfg(feature = "svg")]
    pub fn set_svg_fonts(&mut self, fonts: &Arc<usvg::fontdb::Database>) {
        self.svg_fonts = Arc::clone(fonts);
        self.each_sub_document(|document| document.set_svg_fonts(fonts));
    }

    /// Sets the document's text again, and the lengths its styles measure in a font (`ch`, `ex`).
    fn fonts_came(&mut self) {
        self.invalidate_inline_contexts();
        self.queue_device_changes(DeviceChanges::FONTS);
    }

    fn each_sub_document(&mut self, mut call: impl FnMut(&mut BaseDocument)) {
        for node in &self.sub_document_nodes {
            if let Some(document) = self.nodes[*node].subdoc_mut() {
                call(&mut document.inner_mut());
            }
        }
    }

    /// Whether text of a picture is to be set in one of `fonts`: that of its families, weight and
    /// slant.
    fn pictures_want(&self, fonts: &[Blob<u8>]) -> bool {
        let mut found = TextFonts::default();
        self.add_text_fonts(&mut found);
        let mut font_ctx = self.font_ctx.lock().unwrap();
        found.pictures.iter().any(|(families, weight, italic)| {
            let (width, weight) = (FontWidth::NORMAL, FontWeight::new(f32::from(*weight)));
            let style = slant(*italic);
            families.iter().any(|family| {
                let TextFamily::Named(name) = family else {
                    return false;
                };
                let family = font_ctx.collection.family_by_name(name);
                let font = family
                    .as_ref()
                    .and_then(|family| family.match_font(width, style, weight, true));
                font.is_some_and(|font| {
                    matches!(font.source().kind(), SourceKind::Memory(data) if fonts.contains(data))
                })
            })
        })
    }

    /// Whose the fonts the document is set in are.
    pub fn font_owners(&self) -> &FontOwners {
        &self.font_owners
    }
}

/// Whose the fonts of a document's [`FontContext`] are. A font the document brings itself
/// (`@font-face`) takes the place of every other font of that name as soon as it comes, whichever
/// style sheet or script brought it and whenever: the computer's, and before that the host's. What
/// it lacks (a character, a weight) is not drawn with those: a character it has not got goes to the
/// next family of the text.
#[derive(Clone, Debug, Default)]
pub struct FontOwners {
    /// The families that are the host's own.
    pub host: HashSet<FamilyId>,
    /// Those that are the computer's ([`BaseDocument::add_lent_fonts`]).
    pub lent: HashSet<FamilyId>,
    /// The fonts the document brought, in the order they came.
    own: Vec<(Blob<u8>, FontFaceOverrides)>,
}

impl FontOwners {
    /// Of a document whose host's own families are `host`.
    pub fn of_host(host: HashSet<FamilyId>) -> Self {
        Self {
            host,
            ..Default::default()
        }
    }

    /// Adds a font the document brings, described by `face`. One that cannot be read, or a file cut
    /// short, is no font: those of its name stay.
    pub(crate) fn add_own(
        &mut self,
        fonts: &mut FontContext,
        font: Blob<u8>,
        face: FontFaceOverrides,
    ) {
        let name = face.family_name.as_deref();
        // Without the family of the rule, parley reads the name from the font's own metadata, which
        // means CSS `font-family: 'Avenir Book'` won't match a font file that internally
        // identifies as `Avenir 45 Book`.
        let described = FontInfoOverride {
            family_name: name,
            weight: face.weight.map(FontWeight::new),
            style: face.style,
            ..Default::default()
        };
        let mut alone = Collection::new(CollectionOptions {
            shared: false,
            system_fonts: false,
        });
        if !is_whole(font.data())
            || alone
                .register_fonts(font.clone(), Some(described))
                .is_empty()
        {
            return;
        }
        if let Some(family) = name.and_then(|name| fonts.collection.family_id(name))
            && (self.host.remove(&family) | self.lent.remove(&family))
        {
            forget_family(fonts, family);
        }
        fonts
            .collection
            .register_fonts(font.clone(), Some(described));
        self.own.push((font, face));
    }
}

/// Whether every font of a file is all there: no table of it goes on beyond its end.
fn is_whole(file: &[u8]) -> bool {
    let within =
        |offset: u32, length: u32| u64::from(offset) + u64::from(length) <= file.len() as u64;
    skrifa::raw::FileRef::new(file).is_ok_and(|fonts| {
        fonts.fonts().all(|font| {
            font.is_ok_and(|font| {
                let tables = font.table_directory().table_records();
                !tables.is_empty()
                    && tables
                        .iter()
                        .all(|table| within(table.offset(), table.length()))
            })
        })
    })
}

/// Takes the fonts of `family` out: others of that name go before them.
fn forget_family(fonts: &mut FontContext, family: FamilyId) {
    let known = fonts.collection.family(family);
    for font in known.iter().flat_map(|known| known.fonts()) {
        fonts
            .collection
            .unregister_font(family, font.width(), font.style(), font.weight());
    }
}
