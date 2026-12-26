use crate::node::{Node, NodeData};
use color::{AlphaColor, Srgb};
use keyboard_types::Modifiers;
use std::borrow::Cow;
use style::color::AbsoluteColor;

#[cfg(target_os = "macos")]
pub(crate) const ACTION_MOD: Modifiers = Modifiers::META;
#[cfg(not(target_os = "macos"))]
pub(crate) const ACTION_MOD: Modifiers = Modifiers::CONTROL;

pub type Color = AlphaColor<Srgb>;

/// Decode raw font bytes, decompressing WOFF/WOFF2 if the `woff` feature is enabled.
/// Returns the original slice unchanged for TTF/OTF input, and also on decompression
/// failure. With the `woff` feature disabled, all input passes through unchanged.
pub fn decode_font_bytes(bytes: &[u8]) -> Cow<'_, [u8]> {
    if bytes.len() < 4 {
        return Cow::Borrowed(bytes);
    }
    match &bytes[0..4] {
        #[cfg(feature = "woff")]
        b"wOFF" => wuff::decompress_woff1(bytes)
            .map(Cow::Owned)
            .unwrap_or_else(|_| {
                #[cfg(feature = "tracing")]
                tracing::warn!("Failed to decompress woff1 font");
                Cow::Borrowed(bytes)
            }),
        #[cfg(feature = "woff")]
        b"wOF2" => wuff::decompress_woff2(bytes)
            .map(Cow::Owned)
            .unwrap_or_else(|_| {
                #[cfg(feature = "tracing")]
                tracing::warn!("Failed to decompress woff2 font");
                Cow::Borrowed(bytes)
            }),
        _ => Cow::Borrowed(bytes),
    }
}

#[cfg(feature = "svg")]
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
#[cfg(feature = "svg")]
use usvg::fontdb;

/// Which kind of CSS image layer list (`background-image`, `mask-image`, or `border-image`) to
/// flush from style to dedicated storage on the node.
#[derive(Clone, Copy, Debug)]
pub enum ImageLayerKind {
    Background,
    Mask,
    Border,
}

impl ImageLayerKind {
    pub fn image_type(self, idx: usize) -> ImageType {
        match self {
            Self::Background => ImageType::Background(idx),
            Self::Mask => ImageType::Mask(idx),
            Self::Border => ImageType::Border(idx),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum ImageType {
    Image,
    Background(usize),
    Mask(usize),
    Border(usize),
}

/// A point
#[derive(Clone, Debug, Copy, Eq, PartialEq)]
pub struct Point<T> {
    /// The x coordinate
    pub x: T,
    /// The y coordinate
    pub y: T,
}

impl Point<f64> {
    pub const ZERO: Self = Point { x: 0.0, y: 0.0 };
}

// Debug print an RcDom
pub fn walk_tree(indent: usize, node: &Node) {
    // Skip all-whitespace text nodes entirely
    if let NodeData::Text(data) = &node.data {
        if data.content.chars().all(|c| c.is_ascii_whitespace()) {
            return;
        }
    }

    print!("{}", " ".repeat(indent));
    let id = node.id;
    match &node.data {
        NodeData::Document(_) => println!("#Document {id}"),

        NodeData::Text(data) => {
            if data.content.chars().all(|c| c.is_ascii_whitespace()) {
                println!("{id} #text: <whitespace>");
            } else {
                let content = data.content.trim();
                if content.len() > 10 {
                    println!(
                        "#text {id}: {}...",
                        content
                            .split_at(content.char_indices().take(10).last().unwrap().0)
                            .0
                            .escape_default()
                    )
                } else {
                    println!("#text {id}: {}", data.content.trim().escape_default())
                }
            }
        }

        NodeData::Comment { .. } => println!("<!-- COMMENT {id} -->"),

        NodeData::AnonymousBlock(_) => println!("{id} AnonymousBlock"),

        NodeData::Element(data) => {
            print!("<{} {id}", data.name.local);
            for attr in data.attrs.iter() {
                print!(" {}=\"{}\"", attr.name.local, attr.value);
            }
            if !node.children.is_empty() {
                println!(">");
            } else {
                println!("/>");
            }
        } // NodeData::Doctype {
          //     ref name,
          //     ref public_id,
          //     ref system_id,
          // } => println!("<!DOCTYPE {} \"{}\" \"{}\">", name, public_id, system_id),
          // NodeData::ProcessingInstruction { .. } => unreachable!(),
    }

    if !node.children.is_empty() {
        for child_id in node.children.iter() {
            walk_tree(indent + 2, node.with(*child_id));
        }

        if let NodeData::Element(data) = &node.data {
            println!("{}</{}>", " ".repeat(indent), data.name.local);
        }
    }
}

#[cfg(feature = "svg")]
thread_local! {
    /// The pictures SVG images on this thread linked and did not draw ([`parse_svg_image`]).
    static UNREAD_SVG_IMAGES: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The pictures SVG images parsed on this thread linked by anything but a `data:` URL since the
/// last call: never read, so not drawn. A renderer reports them as resources it could not load.
#[cfg(feature = "svg")]
pub fn take_unread_svg_images() -> Vec<String> {
    UNREAD_SVG_IMAGES.with(|unread| std::mem::take(&mut *unread.borrow_mut()))
}

/// A family name that marks a face of [`DocumentConfig::svg_fonts`](crate::DocumentConfig::svg_fonts)
/// as one that draws only text that names another of its families, never the characters some other
/// face lacks.
#[cfg(feature = "svg")]
pub const NAMED_ONLY: &str = "-kition-named-only";

#[cfg(feature = "svg")]
fn has_character(fonts: &fontdb::Database, face: fontdb::ID, character: char) -> bool {
    use skrifa::MetadataProvider;
    let has = |data: &[u8], index| skrifa::FontRef::from_index(data, index).is_ok_and(|font| font.charmap().map(character).is_some());
    fonts.with_face_data(face, has).unwrap_or(false)
}

/// The face `fonts` has for the first of `families` it knows, as `font` asks for it. A family's name
/// is the same whatever its case, as in CSS: `fonts` has them in lower case
/// ([`DocumentConfig::svg_fonts`](crate::DocumentConfig::svg_fonts)).
#[cfg(feature = "svg")]
fn face_of(families: &[usvg::FontFamily], font: &usvg::Font, fonts: &fontdb::Database) -> Option<fontdb::ID> {
    families.iter().find_map(|family| {
        let name;
        let family = match family {
            usvg::FontFamily::Named(given) => {
                name = given.to_lowercase();
                fontdb::Family::Name(&name)
            }
            usvg::FontFamily::Serif => fontdb::Family::Serif,
            usvg::FontFamily::SansSerif => fontdb::Family::SansSerif,
            usvg::FontFamily::Cursive => fontdb::Family::Cursive,
            usvg::FontFamily::Fantasy => fontdb::Family::Fantasy,
            usvg::FontFamily::Monospace => fontdb::Family::Monospace,
        };
        fonts.query(&fontdb::Query {
            families: &[family],
            weight: fontdb::Weight(font.weight()),
            stretch: font.stretch().into(),
            style: font.style().into(),
        })
    })
}

/// The face for a character the ones in `used` lack: that of the next family the text names which has
/// it, then usvg's choice among those not [`NAMED_ONLY`].
#[cfg(feature = "svg")]
fn fallback_face(character: char, font: &usvg::Font, used: &[fontdb::ID], fonts: &mut Arc<fontdb::Database>) -> Option<fontdb::ID> {
    let mut named = font.families().iter().filter_map(|family| face_of(std::slice::from_ref(family), font, fonts));
    if let Some(face) = named.find(|face| !used.contains(face) && has_character(&*fonts, *face, character)) {
        return Some(face);
    }
    let next = usvg::FontResolver::default_fallback_selector();
    let mut used = used.to_vec();
    loop {
        let face = next(character, font, &used, fonts)?;
        let named_only = |face: &fontdb::FaceInfo| face.families.iter().any(|(name, _)| name == NAMED_ONLY);
        if !fonts.face(face).is_some_and(named_only) {
            return Some(face);
        }
        used.push(face);
    }
}

/// Parse an SVG image, its text drawn with `fonts` (the document's). A picture it links
/// (`<image href>`) is drawn only from a `data:` URL: any other link is never read (usvg's default
/// reads it as a path of the machine, relative to the process's folder) and is kept for
/// [`take_unread_svg_images`]. The page's other resources come through its `NetProvider`.
#[cfg(feature = "svg")]
pub(crate) fn parse_svg_image(source: &[u8], fonts: &Arc<fontdb::Database>) -> Result<crate::node::SvgImageData, usvg::Error> {
    let lacks_font = AtomicBool::new(false);
    let options = usvg::Options {
        fontdb: Arc::clone(fonts),
        font_resolver: usvg::FontResolver {
            select_font: Box::new(|font, fonts| {
                // The families it names, then the one usvg takes for text without any.
                let face = face_of(font.families(), font, fonts).or_else(|| face_of(&[usvg::FontFamily::Serif], font, fonts));
                lacks_font.fetch_or(face.is_none(), Ordering::Relaxed);
                face
            }),
            select_fallback: Box::new(fallback_face),
        },
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: usvg::ImageHrefResolver::default_data_resolver(),
            resolve_string: Box::new(|href: &str, _: &usvg::Options| {
                UNREAD_SVG_IMAGES.with(|unread| {
                    let mut unread = unread.borrow_mut();
                    if unread.len() < 256 {
                        unread.push(href.chars().take(2048).collect());
                    }
                });
                None
            }),
        },
        ..Default::default()
    };
    let image = crate::node::SvgImageData::from_data(source, &options)?;
    Ok(crate::node::SvgImageData { lacks_font: lacks_font.load(Ordering::Relaxed), ..image })
}

pub trait ToColorColor {
    /// Converts a color into the `AlphaColor<Srgb>` type from the `color` crate
    fn as_color_color(&self) -> Color;
}
impl ToColorColor for AbsoluteColor {
    fn as_color_color(&self) -> Color {
        Color::new(
            *self
                .to_color_space(style::color::ColorSpace::Srgb)
                .raw_components(),
        )
    }
}

#[cfg(all(test, feature = "svg"))]
mod svg_tests {
    use super::parse_svg_image;

    #[test]
    fn svg_without_xmlns_parses() {
        let src = br#"<svg viewBox="0 0 24 24"><path d="M0 0h24v24H0z"/></svg>"#;
        let svg = parse_svg_image(src, &Default::default()).unwrap();
        assert!(!svg.tree.root().children().is_empty());
    }

    #[test]
    fn missing_height_is_computed_from_width_and_viewbox_ratio() {
        let src = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="200"><rect width="100%" height="100%" fill="green"/></svg>"#;
        let svg = parse_svg_image(src, &Default::default()).unwrap();
        assert_eq!(svg.intrinsic_width(), Some(200.0));
        assert_eq!(svg.intrinsic_height(), None);
        assert_eq!(svg.viewbox_aspect_ratio(), Some(1.0));
        assert_eq!(svg.tree.size().width(), 200.0);
        assert_eq!(svg.intrinsic_size(), (200.0, 200.0));
    }

    #[test]
    fn viewbox_only_has_no_intrinsic_dimensions() {
        let src = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 485 58"></svg>"#;
        let svg = parse_svg_image(src, &Default::default()).unwrap();
        assert_eq!(svg.intrinsic_width(), None);
        assert_eq!(svg.intrinsic_height(), None);
        // The aspect ratio is still available from the viewBox.
        assert!((svg.aspect_ratio() - (485.0 / 58.0)).abs() < 1e-3);
    }

    #[test]
    fn absolute_dimensions_are_intrinsic() {
        let src = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="16" viewBox="0 0 48 32"></svg>"#;
        let svg = parse_svg_image(src, &Default::default()).unwrap();
        assert_eq!(svg.intrinsic_width(), Some(24.0));
        assert_eq!(svg.intrinsic_height(), Some(16.0));
    }

    #[test]
    fn percentage_dimensions_are_not_intrinsic() {
        let src = br#"<svg xmlns="http://www.w3.org/2000/svg" width="100%" height="50%" viewBox="0 0 200 100"></svg>"#;
        let svg = parse_svg_image(src, &Default::default()).unwrap();
        assert_eq!(svg.intrinsic_width(), None);
        assert_eq!(svg.intrinsic_height(), None);
    }

    #[test]
    fn unit_lengths_are_intrinsic() {
        let src = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24px" height="1.5em" viewBox="0 0 48 32"></svg>"#;
        let svg = parse_svg_image(src, &Default::default()).unwrap();
        assert!(svg.intrinsic_width().is_some());
        assert!(svg.intrinsic_height().is_some());
    }

    #[test]
    fn non_numeric_dimensions_are_not_intrinsic() {
        let src = br#"<svg xmlns="http://www.w3.org/2000/svg" width="auto" height="foo" viewBox="0 0 200 100"></svg>"#;
        let svg = parse_svg_image(src, &Default::default()).unwrap();
        assert_eq!(svg.intrinsic_width(), None);
        assert_eq!(svg.intrinsic_height(), None);
    }
}

/// Creates an markup5ever::QualName.
/// Given a local name and an optional namespace
#[macro_export]
macro_rules! qual_name {
    ($local:tt $(, $ns:ident)?) => {
        $crate::QualName {
            prefix: None,
            ns: $crate::ns!($($ns)?),
            local: $crate::local_name!($local),
        }
    };
}

/// Horizontal glyph masks use four device-pixel phases along the baseline.
/// Keep perpendicular baseline snapping and preserve rotated glyph advances.
/// Layout metrics remain in CSS pixels; this is a paint-origin adjustment only.
pub fn snap_glyph_baseline(transform: kurbo::Affine, x: f32, y: f32) -> (f32, f32) {
    let [a, b, _, _, _, _] = transform.as_coeffs();
    if transform.determinant().abs() < 1e-12 {
        return (x, y);
    }
    let mut point = transform * kurbo::Point::new(f64::from(x), f64::from(y));
    if b.abs() < 1e-8 {
        point.x = (point.x * 4.0 + 0.5).floor() * 0.25;
        point.y = (point.y + 0.5).floor();
    } else if a.abs() < 1e-8 {
        point.x = (point.x + 0.5).floor();
    } else {
        return (x, y);
    }
    let point = transform.inverse() * point;
    (point.x as f32, point.y as f32)
}

/// Split stem widening across outline edges in final raster pixels, then
/// convert back to glyph-local units so transforms do not magnify the cap.
pub fn glyph_embolden(font_size: f32, transform: kurbo::Affine) -> kurbo::Vec2 {
    let [a, b, c, d, _, _] = transform.as_coeffs();
    let edge = |coefficient: f64, scale: f64| {
        if !scale.is_finite() || scale < 1e-12 || !font_size.is_finite() || font_size <= 0.0 {
            return 0.0;
        }
        (coefficient * f64::from(font_size) * scale).min(0.3) * 0.5 / scale
    };
    kurbo::Vec2::new(edge(0.015125, a.hypot(b)), edge(0.0121, c.hypot(d)))
}
