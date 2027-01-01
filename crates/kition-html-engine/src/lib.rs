//! Browser-free HTML/CSS rasterization shared by native and wasm32 builds.
//! The caller supplies every resource. This crate never reads files or the network: the page's
//! resources come from [`Resources`] (`data:` URLs, `https://kit.invalid/...`, and the bytes the
//! host keeps, `kition-asset:<sha256>`, see [`asset_key`]), scripts fetch and import only through
//! the same map, and an SVG image draws only pictures written into it
//! (`blitz_dom::util::take_unread_svg_images` lists the others, reported as unavailable).

use anyrender::{PaintScene as _, render_to_buffer};
use anyrender_vello_cpu::VelloCpuImageRenderer;
use blitz_dom::{Document, DocumentConfig, FontOwners, TextFamily, util::Color};
use blitz_traits::net::{Bytes, NetHandler, NetProvider, Request};
use blitz_traits::shell::{ColorScheme, Viewport};
use blitz_vibey_script::{FetchError, ScriptDocument, ScriptFetcher};
use parley::FontContext;
use parley::fontique::{Blob, Collection, CollectionOptions, FontInfo, FontInfoOverride, GenericFamily, Script, SourceCache};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, AtomicUsize, Ordering},
};

mod autoplay;
mod blur;
mod elements;
mod gradients;
pub mod lent;
mod opacity;
pub mod package;
mod paths;
mod scene;
pub use autoplay::Recording;
mod session_handle;
pub use elements::PAGE_LIMIT;
pub use session_handle::SessionHandle;

pub const ENGINE_REVISION: &str = "21edc92d90d8f8bedadd3f9ecb14b1ad950952eb";
pub type Resources = BTreeMap<String, Vec<u8>>;

/// The path Inter has among a page's font files: a page that brings its own there draws with that.
const INTER: &str = "/assets/Inter-Variable.ttf";

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RenderOptions {
    pub width: u32,
    pub height: u32,
    pub scale: f64,
    pub dark: bool,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self { width: 640, height: 480, scale: 1.0, dark: false }
    }
}

pub struct Rendered {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub diagnostics: Vec<String>,
    pub geometry: Vec<serde_json::Value>,
}

impl Rendered {
    pub fn png(&self) -> Result<Vec<u8>, String> {
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, self.width, self.height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
            writer.write_image_data(&self.rgba).map_err(|e| e.to_string())?;
        }
        Ok(bytes)
    }
}

/// The scheme of a reference to bytes the host keeps (`kition-asset:<sha256>`, `KitModel` M30).
pub const ASSET_SCHEME: &str = "kition-asset";

/// The key of [`Resources`] that holds the bytes a page names `url`, when `url` is a reference to
/// bytes the host keeps: exactly `kition-asset:` and 64 lower-case hexadecimal characters, with
/// no query or fragment. Anything else (another hash length, upper case, a path, `?`, `#`) names
/// no asset and is never looked up; the other keys of [`Resources`] are paths, which start with
/// `/`, so an asset's key is never one of them.
pub fn asset_key(url: &url::Url) -> Option<&str> {
    let hash = url.as_str().strip_prefix(ASSET_SCHEME)?.strip_prefix(':')?;
    (hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))).then_some(url.as_str())
}

/// The bytes of the asset `url` names ([`asset_key`]), when the caller supplied them.
fn asset_bytes(resources: &Resources, url: &url::Url) -> Option<Vec<u8>> {
    asset_key(url).and_then(|key| resources.get(key)).cloned()
}

struct ResourceProvider {
    resources: Resources,
    requests: AtomicUsize,
    diagnostics: Mutex<Vec<String>>,
}

impl NetProvider for ResourceProvider {
    fn fetch(&self, _document: usize, request: Request, handler: Box<dyn NetHandler>) {
        self.requests.fetch_add(1, Ordering::SeqCst);
        let url = request.url.to_string();
        let data = if request.url.scheme() == "data" {
            data_url::DataUrl::process(&url).ok().and_then(|value| value.decode_to_vec().ok().map(|(bytes, _)| bytes))
        } else if request.url.scheme() == "https" && request.url.host_str() == Some("kit.invalid") {
            self.resources.get(request.url.path()).cloned()
        } else if request.url.scheme() == ASSET_SCHEME {
            asset_bytes(&self.resources, &request.url)
        } else {
            None
        };
        match data {
            Some(bytes) => handler.bytes(url, Bytes::from(bytes)),
            None => {
                if let Ok(mut diagnostics) = self.diagnostics.lock() {
                    diagnostics.push(format!("resource-unavailable: {url}"));
                }
                // Complete the request, including failed linked stylesheets, so layout cannot hang.
                handler.bytes(url, Bytes::new());
            }
        }
    }
}

/// Fonts a host added for every page of the process ([`add_font`]), in the order added.
static ADDED_FONTS: Mutex<Vec<Arc<Vec<u8>>>> = Mutex::new(Vec::new());
/// How many times the fonts changed ([`add_font`], [`package::add`]): an open page draws again with
/// the new set.
static FONTS_GENERATION: AtomicU64 = AtomicU64::new(0);

/// Adds a font file (TrueType, OpenType or a collection; WOFF when built with it) for every page
/// of the process. Answers how many
/// faces it added: 0 for bytes that are no font, or a file added before. The CSS generic families
/// take the faces their family names say ([`FaceRole`]): a serif face serves `serif`, a monospace
/// one `monospace`, an emoji face emoji, and a Chinese, Japanese or Korean face the characters the
/// others lack.
pub fn add_font(bytes: &[u8]) -> usize {
    let Some((bytes, faces)) = read_font(bytes) else { return 0 };
    let Ok(mut added) = ADDED_FONTS.lock() else {
        return 0;
    };
    if added.iter().any(|known| **known == bytes) {
        return 0;
    }
    added.push(Arc::new(bytes));
    FONTS_GENERATION.fetch_add(1, Ordering::SeqCst);
    faces
}

/// A font file as it is registered, and how many faces it has; `None` for bytes that are no font.
fn read_font(bytes: &[u8]) -> Option<(Vec<u8>, usize)> {
    let bytes = blitz_dom::util::decode_font_bytes(bytes).into_owned();
    let faces = skrifa::raw::FileRef::new(&bytes).ok()?.fonts().filter(Result::is_ok).count();
    (faces > 0).then_some((bytes, faces))
}

/// Changes whenever a font is added.
pub fn fonts_generation() -> u64 {
    FONTS_GENERATION.load(Ordering::SeqCst)
}

/// Whether `scene` draws a glyph its face does not have (glyph 0).
fn misses_a_glyph(scene: &anyrender::Scene) -> bool {
    scene.commands.iter().any(|command| match command {
        anyrender::recording::RenderCommand::GlyphRun(run) => run.glyphs.iter().any(|glyph| glyph.id == 0),
        _ => false,
    })
}

/// A font file a page draws with.
pub(crate) struct PageFont {
    bytes: Arc<Vec<u8>>,
    /// Its family, when it is one of the kit's ([`package`]).
    of_kit: Option<&'static str>,
}

/// The name the kit's font of `family` always goes by: the generic families and what other fonts lack
/// are drawn by it. It goes by the family's own name too, until a page or the host brings a font of
/// that name.
fn kit_name(family: &str) -> String {
    format!("{family} (kit)")
}

/// The faces of a file as a family called `name`.
fn named(name: &str) -> FontInfoOverride<'_> {
    FontInfoOverride { family_name: Some(name), ..Default::default() }
}

/// The fonts besides those the host lent that a page was laid out with: the kit's files that had come,
/// and how many the host had added.
#[derive(Clone, Copy, PartialEq, Eq)]
struct FontsHere {
    package: package::Here,
    added: usize,
}

impl FontsHere {
    fn now() -> Self {
        Self { package: package::here(), added: ADDED_FONTS.lock().map_or(0, |added| added.len()) }
    }
}

/// The fonts a page draws with: its resources' font files, Inter among them once it came, the kit's
/// others that came ([`package`]), then the fonts the host added. Those of the operating system are
/// not here: a page has only what the host lent of them ([`lent`]).
fn page_fonts(resources: &Resources) -> Vec<PageFont> {
    let mut own: BTreeMap<&str, PageFont> = resources
        .iter()
        .filter(|(path, _)| path.ends_with(".ttf") || path.ends_with(".otf") || path.ends_with(".ttc"))
        .map(|(path, bytes)| (path.as_str(), PageFont { bytes: Arc::new(bytes.clone()), of_kit: None }))
        .collect();
    if let Some(inter) = package::inter() {
        own.entry(INTER).or_insert(inter);
    }
    let mut fonts: Vec<PageFont> = own.into_values().collect();
    fonts.extend(package::came());
    if let Ok(added) = ADDED_FONTS.lock() {
        fonts.extend(added.iter().map(|bytes| PageFont { bytes: bytes.clone(), of_kit: None }));
    }
    fonts
}

/// What a face is for, by its family name: the CSS generic families it serves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaceRole {
    Sans,
    Serif,
    Mono,
    Emoji,
    /// Chinese, Japanese and Korean: the characters the other faces lack.
    Cjk,
}

/// The role of a face named `family`.
pub fn face_role(family: &str) -> FaceRole {
    let name = family.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
    if has(&["emoji"]) {
        FaceRole::Emoji
    } else if has(&["mono", "code", "courier", "cousine", "consol", "menlo"]) {
        FaceRole::Mono
    } else if has(&["fallback", "cjk", " sc", " tc", " jp", " kr", "hei", "song", "ming", "gothic", "mincho"]) {
        FaceRole::Cjk
    } else if has(&["sans"]) {
        FaceRole::Sans
    } else if has(&["serif", "lora", "tinos", "caladea", "times", "georgia", "garamond", "merriweather", "playfair", "baskerville"]) {
        FaceRole::Serif
    } else {
        FaceRole::Sans
    }
}

/// The characters of `text` that `fonts` have.
fn characters_of(fonts: &[FontInfo], text: &BTreeSet<char>) -> BTreeSet<char> {
    let mut has = BTreeSet::new();
    for font in fonts {
        let Some(file) = font.load(None) else { continue };
        let Some(characters) = font.charmap_index().charmap(file.data()) else { continue };
        has.extend(text.iter().copied().filter(|ch| characters.map(*ch).is_some_and(|glyph| glyph != 0)));
    }
    has
}

/// The scripts a Chinese, Japanese or Korean face is the fallback for.
const CJK_SCRIPTS: [[u8; 4]; 5] = [*b"Hani", *b"Hira", *b"Kana", *b"Hang", *b"Bopo"];

/// The page's fonts and the kit's, and which families are the kit's: those give way to a font of
/// their name that the page brings later or the host lends.
fn font_context(resources: &Resources) -> (FontContext, FontOwners) {
    let mut context = FontContext {
        source_cache: SourceCache::new_shared(),
        collection: Collection::new(CollectionOptions { shared: false, system_fonts: false }),
    };
    let (mut of_kit, mut cjk) = (Vec::new(), Vec::new());
    for font in page_fonts(resources) {
        let file = Blob::new(font.bytes);
        let name = font.of_kit.map(kit_name);
        for (id, _) in context.collection.register_fonts(file.clone(), name.as_deref().map(named)) {
            let role = context.collection.family_name(id).map_or(FaceRole::Sans, face_role);
            let generics: &[GenericFamily] = match role {
                FaceRole::Sans => &[GenericFamily::SansSerif, GenericFamily::SystemUi, GenericFamily::UiSansSerif],
                FaceRole::Serif => &[GenericFamily::Serif, GenericFamily::UiSerif],
                FaceRole::Mono => &[GenericFamily::Monospace, GenericFamily::UiMonospace],
                FaceRole::Emoji => &[GenericFamily::Emoji],
                FaceRole::Cjk => {
                    cjk.push(id);
                    &[]
                }
            };
            for generic in generics {
                context.collection.append_generic_families(*generic, std::iter::once(id));
            }
        }
        of_kit.extend(font.of_kit.map(|family| (family, file)));
    }
    let mut host = HashSet::new();
    for (family, file) in of_kit {
        if !lent::has(family) && context.collection.family_id(family).is_none() {
            host.extend(context.collection.register_fonts(file, Some(named(family))).into_iter().map(|(id, _)| id));
        }
    }
    // A generic family without a face of its own is served by the sans-serif ones. The Chinese,
    // Japanese and Korean faces follow, and are the fallback of their scripts for named families
    // that lack them.
    let sans: Vec<_> = context.collection.generic_families(GenericFamily::SansSerif).collect();
    for generic in [
        GenericFamily::SansSerif,
        GenericFamily::SystemUi,
        GenericFamily::UiSansSerif,
        GenericFamily::Serif,
        GenericFamily::UiSerif,
        GenericFamily::Monospace,
        GenericFamily::UiMonospace,
        GenericFamily::Cursive,
        GenericFamily::Fantasy,
    ] {
        if context.collection.generic_families(generic).next().is_none() {
            context.collection.append_generic_families(generic, sans.iter().copied());
        }
        context.collection.append_generic_families(generic, cjk.iter().copied());
    }
    for script in CJK_SCRIPTS {
        for locale in [None, Some("zh-CN"), Some("zh-TW"), Some("zh-HK"), Some("ja"), Some("ko")] {
            let script = Script::from_bytes(script);
            let key = match locale {
                Some(locale) => parley::fontique::FallbackKey::from((script, locale)),
                None => parley::fontique::FallbackKey::from(script),
            };
            context.collection.append_fallbacks(key, cjk.iter().copied());
        }
    }
    (context, FontOwners::of_host(host))
}

/// The fonts SVG text draws with: the page's ([`page_fonts`]) and those the host lent, each under the
/// names it has in HTML text ([`font_context`]), in lower case; its generic families the faces that
/// serve them there ([`face_role`]; Inter for any without one).
fn svg_fonts(resources: &Resources) -> Arc<usvg::fontdb::Database> {
    use usvg::fontdb::{Database, FaceInfo, Language, Source};
    let faces_of = |font: PageFont| {
        let mut file = Database::new();
        file.load_font_source(Source::Binary(font.bytes));
        (font.of_kit, file.faces().cloned().collect::<Vec<_>>())
    };
    let files: Vec<_> = page_fonts(resources).into_iter().map(faces_of).collect();
    let names = |face: &FaceInfo| face.families.iter().map(|(name, language)| (name.to_lowercase(), *language)).collect::<Vec<_>>();
    let of_page = files.iter().filter(|(of_kit, _)| of_kit.is_none()).flat_map(|(_, faces)| faces);
    let taken: BTreeSet<String> = of_page.flat_map(names).map(|(name, _)| name).collect();
    let mut db = Database::new();
    let mut first: BTreeMap<&'static str, String> = BTreeMap::new();
    for (of_kit, face) in files.into_iter().flat_map(|(of_kit, faces)| faces.into_iter().map(move |face| (of_kit, face))) {
        let mut families = names(&face);
        if let Some(family) = of_kit {
            families.retain(|(name, _)| !taken.contains(name) && !lent::has(family));
            families.insert(0, (kit_name(family).to_lowercase(), Language::English_UnitedStates));
        }
        if let Some((family, _)) = families.first() {
            let role = match face_role(family) {
                FaceRole::Serif => Some("serif"),
                FaceRole::Mono => Some("monospace"),
                FaceRole::Sans => Some("sans-serif"),
                FaceRole::Emoji | FaceRole::Cjk => None,
            };
            if let Some(role) = role {
                first.entry(role).or_insert_with(|| family.clone());
            }
        }
        db.push_face_info(FaceInfo { families, ..face });
    }
    let sans = first.get("sans-serif").cloned().unwrap_or_else(|| "inter".to_owned());
    db.set_sans_serif_family(sans.clone());
    db.set_serif_family(first.get("serif").cloned().unwrap_or_else(|| sans.clone()));
    db.set_monospace_family(first.get("monospace").cloned().unwrap_or_else(|| sans.clone()));
    db.set_cursive_family(sans.clone());
    db.set_fantasy_family(sans);
    lent::add_to_svg(&mut db);
    Arc::new(db)
}

/// Render the initial frame, including scripts and the first animation frame.
/// Source bytes are never rewritten by JavaScript DOM mutations.
pub fn render(html: &str, resources: Resources, options: &RenderOptions) -> Result<Rendered, String> {
    Session::new(html, resources, options)?.frame(options.scale)
}

fn dimensions(options: &RenderOptions) -> Result<(u32, u32), String> {
    if options.width == 0 || options.height == 0 || !options.scale.is_finite() || options.scale <= 0.0 || options.scale > 4.0 {
        return Err("invalid viewport or scale (expected 0 < scale <= 4)".into());
    }
    let width = (f64::from(options.width) * options.scale).round();
    let height = (f64::from(options.height) * options.scale).round();
    if width < 1.0 || height < 1.0 || width > 16384.0 || height > 16384.0 || width * height > 16_777_216.0 {
        return Err("render target must contain 1 to 16,777,216 pixels".into());
    }
    Ok((width as u32, height as u32))
}

/// How often the timers of a page fire in one step, and how many callbacks those may be together.
const TIMER_BATCHES: usize = 128;
const TIMER_CALLS: u64 = 16_384;
/// What a page is told whose timers fire more often than one step runs them.
const TIMER_LIMIT: &str = "html.javascript-timer-limit: the page's timers fired as often as one step allows; the others run in the next";

/// A live DOM and script context. It stays on its creating thread.
pub struct Session {
    document: ScriptDocument,
    provider: Arc<ResourceProvider>,
    options: RenderOptions,
    diagnostics: Vec<String>,
    /// The fonts it is laid out with.
    fonts: FontsHere,
    /// The page's time when it was first drawn, the start of its CSS animations; none before.
    drawn_at: Option<std::time::Duration>,
}

impl Session {
    pub fn new(html: &str, resources: Resources, options: &RenderOptions) -> Result<Self, String> {
        // Preview and still pictures include the first animation callback.
        Self::start(html, resources, options, 16)
    }

    fn start(html: &str, resources: Resources, options: &RenderOptions, first_frame_ms: u64) -> Result<Self, String> {
        if html.len() > 16 * 1024 * 1024 {
            return Err("HTML exceeds the 16 MiB input limit".into());
        }
        let (width, height) = dimensions(options)?;
        // Enable the selector implementation before parsing author stylesheets.
        style_config::set_pref!("layout.css.has-selector.enabled", true);
        style_config::set_pref!("layout.css.appearance.enabled", true);
        style_config::set_pref!("layout.css.font-synthesis.enabled", true);
        style_config::set_pref!("layout.css.writing-mode.sideways.enabled", true);
        style_config::set_pref!("layout.css.container-queries.enabled", true);
        style_config::set_pref!("layout.css.grid-template-subgrid-value.enabled", true);
        style_config::set_pref!("layout.css.columns.enabled", true);
        let here = FontsHere::now();
        let (fonts, font_owners) = font_context(&resources);
        let svg_fonts = svg_fonts(&resources);
        let provider = Arc::new(ResourceProvider { resources, requests: AtomicUsize::new(0), diagnostics: Mutex::new(Vec::new()) });
        let document = ScriptDocument::from_html(
            html,
            DocumentConfig {
                base_url: Some("https://kit.invalid/cases/document.html".into()),
                viewport: Some(Viewport::new(width, height, options.scale as f32, if options.dark { ColorScheme::Dark } else { ColorScheme::Light })),
                font_ctx: Some(fonts),
                font_owners,
                svg_fonts: Some(svg_fonts),
                net_provider: Some(provider.clone()),
                ..Default::default()
            },
        );
        let document = document
            .without_timer_thread()
            .with_canvas_scene_preparer(|scene, width, height| {
                // What a script writes on a canvas is not known here.
                if !package::awaits_inter() && misses_a_glyph(scene) {
                    package::want_all();
                }
                opacity::prepare(scene);
                paths::prepare(scene);
                gradients::prepare_gradients(scene, width, height);
            })
            .with_virtual_time()
            .with_fetcher(ScriptResources(provider.clone()));
        let mut session = Self { document, provider, options: options.clone(), diagnostics: Vec::new(), fonts: here, drawn_at: None };
        session.document.inner_mut().add_lent_fonts(&lent::fonts());
        session.settle()?;
        session.document.execute_scripts();
        if first_frame_ms == 0 {
            // The timers of 0 ms come before the first animation frame, and may ask for it.
            session.advance(0)?;
            session.document.frame_now();
        }
        session.advance(first_frame_ms)?;
        session.drawn_at = Some(session.document.page_time());
        Ok(session)
    }

    /// Sets the page's text in the fonts that came since it was laid out, the kit's ([`package::add`])
    /// and those the host lent ([`lent::add`]), with its scripts as they are: what a click opened stays
    /// open. Answers whether the page shows them: not when an SVG image or a canvas has text to set in
    /// one, since they keep the fonts they were drawn with, nor when the host added a font for every
    /// page ([`add_font`]). Such a page has to be laid out again.
    pub fn add_fonts(&mut self) -> bool {
        let here = FontsHere::now();
        if here.added != self.fonts.added {
            return false;
        }
        let resources = &self.provider.resources;
        let mut document = self.document.inner_mut();
        let lent = lent::fonts();
        if !document.add_lent_fonts(&lent) {
            return false;
        }
        if here != self.fonts {
            if document.picture_text().is_none_or(|text| package::draws(self.fonts.package, here.package, &text)) {
                return false;
            }
            let (fonts, owners) = font_context(resources);
            document.set_fonts(&fonts, &owners);
            document.add_lent_fonts(&lent);
            self.fonts = here;
        }
        document.set_svg_fonts(&svg_fonts(resources));
        true
    }

    /// How the text the page shows now is set, for [`lent::wanted`].
    pub fn page_text(&mut self) -> Result<Vec<lent::PageText>, String> {
        self.settle()?;
        let document = self.document.inner();
        let texts = document.text_fonts();
        let fonts = document.font_context();
        let mut fonts = fonts.lock().map_err(|_| "the page's fonts are unavailable")?;
        // The fallback of Han characters is not among a generic family's own faces: it draws what
        // every family the text names lacks.
        let owners = document.font_owners();
        let stand_ins: Vec<_> = fonts.collection.fallback_families(Script::from_bytes(CJK_SCRIPTS[0])).collect();
        let mut family = |family: TextFamily, text: &BTreeSet<char>| match family {
            TextFamily::Named(name) => {
                let found = fonts.collection.family_by_name(&name).filter(|found| !found.fonts().is_empty() && !owners.lent.contains(&found.id()));
                let own = found.as_ref().is_some_and(|found| !owners.host.contains(&found.id()));
                let has = found.map_or_else(|| package::will_have(&name, text), |found| characters_of(found.fonts(), text));
                lent::PageFamily { name, own, has }
            }
            TextFamily::Generic(name) => {
                let serve = GenericFamily::parse(&name).map(|generic| fonts.collection.generic_families(generic).collect::<Vec<_>>());
                let faces: Vec<_> = serve.unwrap_or_default().into_iter().filter(|id| !stand_ins.contains(id)).collect();
                let mut has = if faces.is_empty() { package::will_have("Inter", text) } else { BTreeSet::new() };
                for found in faces.into_iter().filter_map(|id| fonts.collection.family(id)) {
                    has.extend(characters_of(found.fonts(), text));
                }
                lent::PageFamily { name, own: true, has }
            }
        };
        let page_text = |set: blitz_dom::TextFont| lent::PageText {
            families: set.families.into_iter().map(|named| family(named, &set.text)).collect(),
            weight: set.weight,
            italic: set.italic,
            text: set.text,
        };
        Ok(texts.into_iter().map(page_text).collect())
    }

    /// The time of the page's CSS animations and transitions, in seconds since its first frame, on
    /// the clock its scripts read: a picture of the page as it opened shows their start.
    fn animation_time(&self) -> f64 {
        self.drawn_at.map_or(0.0, |start| self.document.page_time().saturating_sub(start).as_secs_f64())
    }

    /// Whether a CSS animation or transition runs, so that the page changes with time alone.
    fn animating(&self) -> bool {
        self.document.inner().has_running_css_animations()
    }

    fn settle(&mut self) -> Result<(), String> {
        let now = self.animation_time();
        let provider = &self.provider;
        let document = &mut self.document;
        let mut settled = false;
        for _ in 0..32 {
            let before = provider.requests.load(Ordering::SeqCst);
            document.inner_mut().set_animation_time(now);
            document.inner_mut().resolve_now();
            if before == provider.requests.load(Ordering::SeqCst) {
                // Consume responses from style-driven requests before painting.
                document.inner_mut().resolve_now();
                if before == provider.requests.load(Ordering::SeqCst) {
                    settled = true;
                    break;
                }
            }
        }
        if !settled {
            return Err("resource resolution exceeded 32 passes".into());
        }
        Ok(())
    }

    /// Runs the page's clock for `millis`: its timers in deadline order, without wall-clock
    /// sleeps, then its CSS animations. Answers whether the page may look different. Each call is
    /// bounded.
    pub fn advance(&mut self, millis: u64) -> Result<bool, String> {
        if millis > 1000 {
            return Err("time step must not exceed 1000 ms".into());
        }
        let animating = self.animating();
        let ran = self.run_timers(millis)?;
        if ran || animating {
            // Transitions the scripts began start now, and those that ended show their end.
            self.settle()?;
        }
        Ok(ran || animating || self.animating())
    }

    /// Takes in what the page's scripts and files had to report since the last time.
    fn collect_diagnostics(&mut self) {
        self.diagnostics.extend(self.document.take_js_errors().into_iter().map(|error| format!("html.javascript-error: {error}")));
        // Pictures SVG images link by anything but a `data:` URL are never read (KHP A29, A37):
        // like any resource the page cannot load, they are reported.
        self.diagnostics.extend(blitz_dom::util::take_unread_svg_images().into_iter().map(|href| format!("resource-unavailable: {href}")));
        self.diagnostics.extend(self.missing_media());
        self.diagnostics.sort();
        self.diagnostics.dedup();
        self.diagnostics.truncate(256);
    }

    /// The addresses of the files the page asked for so far and was not given, each once; a script
    /// among them. Nothing is drawn.
    pub fn missing_files(&mut self) -> Result<Vec<String>, String> {
        self.settle()?;
        self.collect_diagnostics();
        let mut messages = self.provider.diagnostics.lock().map_err(|_| "resource diagnostics unavailable")?.clone();
        messages.extend(self.diagnostics.iter().cloned());
        let mut files: Vec<String> = messages
            .iter()
            .filter_map(|message| message.split_once("resource-unavailable: ").map(|(_, url)| url))
            .filter_map(|url| url.split_whitespace().next())
            .map(str::to_owned)
            .collect();
        files.sort();
        files.dedup();
        Ok(files)
    }

    fn run_timers(&mut self, millis: u64) -> Result<bool, String> {
        let target = self.document.clock_now() + std::time::Duration::from_millis(millis);
        let mut changed = false;
        let before = self.document.timer_calls();
        for _ in 0..TIMER_BATCHES {
            if self.document.timer_calls() - before >= TIMER_CALLS {
                break;
            }
            let Some(deadline) = self.document.next_timer_deadline().filter(|time| *time <= target) else {
                self.document.advance_clock_to(target);
                return Ok(changed);
            };
            self.document.advance_clock_to(deadline);
            // A script that reads a size sees the animations as they are at its time.
            let now = self.animation_time();
            self.document.inner_mut().set_animation_time(now);
            changed |= self.document.poll(None);
        }
        // The clock keeps the step's time, and the timers still due run in the next step.
        self.document.advance_clock_to(target);
        if !self.diagnostics.iter().any(|message| message == TIMER_LIMIT) {
            self.diagnostics.push(TIMER_LIMIT.into());
        }
        Ok(changed)
    }

    pub fn click(&mut self, x: f32, y: f32) -> Result<bool, String> {
        if !x.is_finite() || !y.is_finite() {
            return Err("invalid click coordinates".into());
        }
        self.settle()?;
        let event = {
            let doc = self.document.inner();
            doc.element_from_page_point(x, y).and_then(|id| doc.get_node(id)).map(|node| {
                let mut event = node.synthetic_click_event_data(Default::default());
                event.coords.client_x = x;
                event.coords.client_y = y;
                event.coords.page_x = x;
                event.coords.page_y = y;
                event.coords.screen_x = x;
                event.coords.screen_y = y;
                blitz_traits::events::DomEvent::new(node.id, blitz_traits::events::DomEventData::Click(event))
            })
        };
        if let Some(event) = event {
            self.document.dispatch_dom_event(event);
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// The element under page point (`x`, `y`) (CSS pixels from the page's top-left corner, as
    /// [`click`](Self::click) takes them), as the page is now (scripts included): `None` over no
    /// element but the page itself (`html`, `body`).
    pub fn element_at(&mut self, x: f32, y: f32) -> Result<Option<ElementAt>, String> {
        if !x.is_finite() || !y.is_finite() {
            return Err("invalid point".into());
        }
        self.settle()?;
        let doc = self.document.inner();
        let Some(id) = doc.element_from_page_point(x, y) else { return Ok(None) };
        let Some(node) = doc.get_node(id) else { return Ok(None) };
        let Some(element) = node.element_data() else { return Ok(None) };
        let tag = element.name.local.to_string();
        if matches!(tag.as_str(), "html" | "body") {
            return Ok(None);
        }
        let text = node.text_content().split_whitespace().collect::<Vec<_>>().join(" ");
        let Some(rect) = doc.get_client_bounding_rect(id) else { return Ok(None) };
        Ok(Some(ElementAt { tag, text, x: rect.x, y: rect.y, width: rect.width, height: rect.height }))
    }

    pub fn frame(&mut self, scale: f64) -> Result<Rendered, String> {
        self.paint(scale, elements::Part::Viewport)
    }

    /// `width` by `height` CSS pixels of the page from (`x`, `y`), wherever on the page they are:
    /// what an editor shows of a page longer than its viewport.
    pub fn area_frame(&mut self, [x, y, width, height]: [u32; 4], scale: f64) -> Result<Rendered, String> {
        let (across, down) = (f64::from(width) * scale, f64::from(height) * scale);
        if width == 0 || height == 0 || across > 16384.0 || down > 16384.0 || across * down > 16_777_216.0 {
            return Err("render target must contain 1 to 16,777,216 pixels".into());
        }
        let area = elements::Region { x: f64::from(x), y: f64::from(y), width: f64::from(width), height: f64::from(height) };
        self.paint(scale, elements::Part::Area(area))
    }

    /// The part of the page `part` names, laid out in the page's viewport.
    fn paint(&mut self, scale: f64, part: elements::Part<'_>) -> Result<Rendered, String> {
        let options = RenderOptions { scale, ..self.options.clone() };
        let (width, height) = dimensions(&options)?;
        self.document.inner_mut().set_viewport(Viewport::new(
            width,
            height,
            scale as f32,
            if options.dark { ColorScheme::Dark } else { ColorScheme::Light },
        ));
        self.settle()?;
        self.collect_diagnostics();
        let document = &mut self.document;
        let provider = &self.provider;
        let geometry = document
            .inner()
            .query_selector_all("#stage *")
            .map_err(|_| "geometry query failed")?
            .into_iter()
            .filter_map(|id| {
                let dom = document.inner();
                let element = dom.get_node(id)?.element_data()?;
                let tag = element.name.local.to_string().to_uppercase();
                if matches!(tag.as_str(), "SCRIPT" | "STYLE" | "DEFS") {
                    return None;
                }
                let rect = dom.get_client_bounding_rect(id)?;
                Some(serde_json::json!({"tag":tag,
                    "id":element.attrs.iter().find(|attr|attr.name.local.to_string()=="id").map(|attr|attr.value.to_string()),
                    "class":element.attrs.iter().find(|attr|attr.name.local.to_string()=="class").map(|attr|attr.value.to_string()),
                "x":rect.x,"y":rect.y,"width":rect.width,"height":rect.height}))
            })
            .collect();
        let region = match part {
            elements::Part::Viewport => None,
            // A page its viewport holds is drawn as the editor draws it.
            elements::Part::Page => {
                Some(self.page_region()).filter(|page| page.width > f64::from(options.width) || page.height > f64::from(options.height))
            }
            elements::Part::Element(selector) => Some(self.region(selector, scale)?),
            elements::Part::Area(area) => Some(area),
        };
        let document = &mut self.document;
        // What is painted reaches the region's far corner; only the region becomes pixels.
        let (reach_x, reach_y) = match region {
            Some(part) => (((part.x + part.width) * scale).ceil() as u32, ((part.y + part.height) * scale).ceil() as u32),
            None => (width, height),
        };
        let mut recording = anyrender::Scene::new();
        recording.fill(
            peniko::Fill::NonZero,
            Default::default(),
            Color::WHITE,
            Default::default(),
            &peniko::kurbo::Rect::new(0.0, 0.0, f64::from(reach_x), f64::from(reach_y)),
        );
        let paint_diagnostics =
            blitz_paint::paint_scene_with_diagnostics(&mut recording, &mut document.inner_mut(), options.scale, reach_x, reach_y, 0, 0);
        // Text a script put together is not in the source ([`package::want_for`]), and what it wrote
        // in a field is not in the page's text either.
        if package::awaits() && !package::awaits_inter() && misses_a_glyph(&recording) {
            let text = document.inner().try_root_element().map(|root| root.text_content()).unwrap_or_default();
            if !package::want_for(&text) {
                package::want_all();
            }
        }
        let mut diagnostics = provider.diagnostics.lock().map_err(|_| "resource diagnostics unavailable")?.clone();
        diagnostics.extend(paint_diagnostics);
        if document.inner().layout_dependencies_unstable() {
            // Size containment keeps container queries from cycling, so no page within the limits
            // gets here; if the engine does, the render fails rather than draw a layout it knows
            // is unsettled.
            return Err("layout did not settle: container sizes or inherited grid tracks changed in every one of 32 style/layout passes".into());
        }
        diagnostics.extend(self.diagnostics.clone());
        let (width, height) = match region {
            Some(part) => {
                let mut moved = anyrender::Scene::new();
                moved.append_scene(recording, peniko::kurbo::Affine::translate((-(part.x * scale).round(), -(part.y * scale).round())));
                recording = moved;
                (((part.width * scale).round() as u32).max(1), ((part.height * scale).round() as u32).max(1))
            }
            None => (width, height),
        };
        opacity::prepare(&mut recording);
        paths::prepare(&mut recording);
        gradients::prepare_gradients(&mut recording, width, height);
        scene::prepare_filters(&mut recording, width, height, &mut diagnostics)?;
        let rgba =
            render_to_buffer::<VelloCpuImageRenderer, _>(|scene| scene.append_scene(recording, peniko::kurbo::Affine::IDENTITY), width, height);
        diagnostics.sort();
        diagnostics.dedup();
        Ok(Rendered { width, height, rgba, diagnostics, geometry })
    }
}

/// An element of the page under a point ([`Session::element_at`]): its tag (lower case), its text
/// (white space collapsed), and its box in CSS pixels from the page's top-left corner.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ElementAt {
    pub tag: String,
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

struct ScriptResources(Arc<ResourceProvider>);
impl ScriptFetcher for ScriptResources {
    fn fetch(&self, url: &url::Url) -> Result<String, FetchError> {
        let bytes = if url.scheme() == "data" {
            let data = data_url::DataUrl::process(url.as_str()).map_err(|_| FetchError::InvalidData("invalid data URL".into()))?;
            Some(data.decode_to_vec().map_err(|_| FetchError::InvalidData("invalid script encoding".into()))?.0)
        } else if url.scheme() == "https"
            && url.host_str() == Some("kit.invalid")
            && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none()
        {
            self.0.resources.get(url.path()).cloned()
        } else if url.scheme() == ASSET_SCHEME {
            asset_bytes(&self.0.resources, url)
        } else {
            None
        };
        let bytes = bytes.ok_or_else(|| FetchError::Unavailable(url.to_string()))?;
        if bytes.len() > 1024 * 1024 {
            return Err(FetchError::InvalidData("script resource exceeds 1 MiB".into()));
        }
        String::from_utf8(bytes).map_err(|_| FetchError::InvalidData("script resource must be UTF-8".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_invalid_and_excessive_render_targets() {
        for options in [
            RenderOptions { width: 0, ..Default::default() },
            RenderOptions { scale: f64::NAN, ..Default::default() },
            RenderOptions { width: u32::MAX, ..Default::default() },
        ] {
            assert!(render("<div></div>", Resources::new(), &options).is_err());
        }
    }

    #[test]
    fn names_the_element_under_a_point() -> Result<(), String> {
        let options = RenderOptions { width: 200, height: 120, ..Default::default() };
        let mut session = Session::new(
            "<!doctype html><style>body{margin:0}h1{margin:0;height:40px;font-size:20px}</style><h1>Spring  concert</h1><p id=x>Doors</p>",
            Resources::new(),
            &options,
        )?;
        let heading = session.element_at(10.0, 10.0)?.ok_or("an element under the heading")?;
        assert_eq!((heading.tag.as_str(), heading.text.as_str()), ("h1", "Spring concert"));
        assert_eq!((heading.x, heading.y, heading.height), (0.0, 0.0, 40.0));
        assert_eq!(session.element_at(10.0, 115.0)?, None, "below the content: the page itself");
        assert!(session.element_at(f32::NAN, 1.0).is_err());
        Ok(())
    }

    #[test]
    fn paints_geometry_without_browser_or_gpu() -> Result<(), String> {
        let output = render(
            "<!doctype html><style>body{margin:0}div{width:20px;height:10px;background:#5645d4}</style><div></div>",
            Resources::new(),
            &RenderOptions { width: 32, height: 24, ..Default::default() },
        )?;
        assert_eq!(&output.rgba[0..4], &[86, 69, 212, 255]);
        assert_eq!(&output.rgba[31 * 4..32 * 4], &[255, 255, 255, 255]);
        assert!(output.png()?.starts_with(b"\x89PNG\r\n\x1a\n"));
        Ok(())
    }
}
