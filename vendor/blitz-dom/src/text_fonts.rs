//! The fonts the text of a document names, for a host that gives the document the fonts it asks
//! for, and those of the computer the host lent.

use std::collections::{BTreeMap, BTreeSet};

use parley::fontique::{Blob, FamilyId, FontInfoOverride, GenericFamily, QueryFamily, SourceKind};
use parley::{FontContext, FontFamilyName};

use crate::node::{ElementData, Node, NodeFlags, SpecialElementData};
use crate::stylo_to_parley::{self, stylo};
use crate::{BaseDocument, Document as _};

/// Text set in named families: the names in the order they are tried, up to a generic family the
/// document's own fonts serve, and the characters set so.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextFont {
    pub families: Vec<String>,
    pub weight: u16,
    pub italic: bool,
    pub text: BTreeSet<char>,
}

/// The characters of each way text is set.
#[derive(Clone, Debug, Default)]
pub(crate) struct TextFonts(BTreeMap<(Vec<String>, u16, bool), BTreeSet<char>>);

impl TextFonts {
    fn add<'a>(
        &mut self,
        families: impl IntoIterator<Item = QueryFamily<'a>>,
        weight: f32,
        italic: bool,
        text: &str,
    ) {
        let mut names = Vec::new();
        for family in families {
            match family {
                QueryFamily::Named(name) => names.push(name.to_owned()),
                // No font serves these two: the next family is tried.
                QueryFamily::Generic(GenericFamily::Cursive | GenericFamily::Fantasy) => {}
                _ => break,
            }
        }
        if !names.is_empty() {
            let set = self
                .0
                .entry((names, weight.round() as u16, italic))
                .or_default();
            set.extend(text.chars().filter(|ch| is_drawn(*ch)));
        }
    }

    /// Text set in the font the styles of `node` say.
    fn add_styled(&mut self, node: &Node, text: &str) {
        let Some(styles) = node.primary_styles() else {
            return;
        };
        let font = styles.get_font();
        self.add(
            font.font_family
                .families
                .iter()
                .map(stylo_to_parley::query_font_family),
            font.font_weight.value(),
            font.font_style != stylo::FontStyle::NORMAL,
            text,
        );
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
                            self.add(
                                font.families().iter().map(|family| match family {
                                    usvg::FontFamily::Named(name) => QueryFamily::Named(name),
                                    usvg::FontFamily::Cursive => {
                                        QueryFamily::Generic(GenericFamily::Cursive)
                                    }
                                    usvg::FontFamily::Fantasy => {
                                        QueryFamily::Generic(GenericFamily::Fantasy)
                                    }
                                    _ => QueryFamily::Generic(GenericFamily::SansSerif),
                                }),
                                f32::from(font.weight()),
                                font.style() != usvg::FontStyle::Normal,
                                chunk
                                    .text()
                                    .get(span.start()..span.end())
                                    .unwrap_or_default(),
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
            .0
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
        for ((families, weight, italic), text) in &self.canvas_fonts.lock().unwrap().0 {
            let set = found
                .0
                .entry((families.clone(), *weight, *italic))
                .or_default();
            set.extend(text);
        }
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
        self.canvas_fonts
            .lock()
            .unwrap()
            .add(families, weight, italic, text);
    }

    /// Adds fonts of the computer, each under a name of its family: a font draws only text that
    /// names its family, and is the fallback of no script and no generic family. The document's own
    /// fonts come first: a name one of them has stays its, and one it brings later (`@font-face`)
    /// takes the place of the computer's. A font added before is skipped.
    pub fn add_lent_fonts(&mut self, fonts: impl IntoIterator<Item = (String, Blob<u8>)>) {
        let mut added = false;
        let mut font_ctx = self.font_ctx.lock().unwrap();
        let collection = &mut font_ctx.collection;
        for (name, font) in fonts {
            if let Some(family) = collection.family_by_name(&name) {
                let has = family.fonts().iter().any(|known| {
                    matches!(known.source().kind(), SourceKind::Memory(data) if *data == font)
                });
                if has || !self.lent_fonts.contains(&family.id()) {
                    continue;
                }
            }
            let named = FontInfoOverride {
                family_name: Some(&name),
                ..Default::default()
            };
            for (family, _) in collection.register_fonts(font, Some(named)) {
                self.lent_fonts.insert(family);
                added = true;
            }
        }
        drop(font_ctx);
        if added {
            self.invalidate_inline_contexts();
        }
    }

    /// Whether the fonts of `family` are the computer's ([`add_lent_fonts`](Self::add_lent_fonts)).
    pub fn is_lent_font(&self, family: FamilyId) -> bool {
        self.lent_fonts.contains(&family)
    }
}

/// Takes the fonts of `family` out: the document brings its own of that name.
pub(crate) fn forget_family(fonts: &mut FontContext, family: FamilyId) {
    let known = fonts.collection.family(family);
    for font in known.iter().flat_map(|known| known.fonts()) {
        fonts
            .collection
            .unregister_font(family, font.width(), font.style(), font.weight());
    }
}
