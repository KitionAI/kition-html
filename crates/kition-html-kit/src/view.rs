//! What the editor shows of the page: its size to the end of its content, and the part looked at.
//! A page longer than its viewport is never drawn whole: only the part a view covers is.
use kition_html_engine::Rendered;
use kition_kit::raster;

use crate::HtmlDocument;

/// The most pixels one picture may have.
pub(crate) const MAX_PIXELS: u64 = 16_777_216;
/// The longest side of one picture, in its own pixels.
const MAX_PICTURE_SIDE: f64 = 16_384.0;
/// The longest side of a page shown, in CSS pixels: beyond it a page is cut.
pub(crate) const MAX_PAGE_SIDE: u32 = 200_000;

/// A part of the page as it was drawn.
pub(crate) struct Shown {
    pub frame: Rendered,
    /// Device pixels per CSS pixel.
    scale: f64,
    /// The part's left, top, right and bottom, in CSS pixels.
    area: [u32; 4],
}

impl Shown {
    fn raster(&self) -> raster::Frame<'_> {
        raster::Frame { rgba: &self.frame.rgba, width: self.frame.width, height: self.frame.height }
    }

    /// Where the part starts, in device pixels: the renderer puts it on a whole one.
    fn origin(&self) -> (f64, f64) {
        let at = |side: u32| (f64::from(side) * self.scale).round();
        (at(self.area[0]), at(self.area[1]))
    }

    fn holds(&self, area: [u32; 4], scale: f64) -> bool {
        self.scale == scale && self.area[0] <= area[0] && self.area[1] <= area[1] && self.area[2] >= area[2] && self.area[3] >= area[3]
    }
}

impl HtmlDocument {
    /// The size of what is shown, in CSS pixels: the page to the end of its content, at least the
    /// viewport it is laid out in, or that viewport alone once a host set one.
    pub(crate) fn shown_size(&self) -> (u32, u32) {
        let viewport = (self.options.width, self.options.height);
        if !self.whole_page {
            return viewport;
        }
        self.follow_fonts();
        if let Some(size) = self.size.get() {
            return size;
        }
        let side = |own: u32, least: u32| own.min(MAX_PAGE_SIDE).max(least);
        let size =
            self.with_session(|session| session.page_size()).map_or(viewport, |(width, height)| (side(width, viewport.0), side(height, viewport.1)));
        self.size.set(Some(size));
        size
    }

    /// The page may look different: it is measured and drawn again when asked for.
    pub(crate) fn draw_again(&self) {
        self.cache.replace(None);
        self.size.set(None);
        self.text.replace(None);
    }

    /// The page is laid out again from its source, its scripts from their start.
    pub(crate) fn lay_out_again(&self) {
        self.draw_again();
        self.script.replace(None);
        self.movie_opens.set(None);
        self.ran.set(false);
        self.clicked.set(false);
    }

    /// The messages of the page as it was drawn last; drawn first when it was not yet.
    pub(crate) fn diagnostics(&self) -> Result<Vec<String>, String> {
        self.follow_fonts();
        if let Some(shown) = self.cache.borrow().as_ref() {
            return Ok(shown.frame.diagnostics.clone());
        }
        let (width, height) = (f64::from(self.options.width), f64::from(self.options.height));
        self.show([0.0, 0.0, width, height], 1.0, |shown| shown.frame.diagnostics.clone())
    }

    /// Calls `call` with a part of the page drawn that holds `view` (left, top, right, bottom in
    /// CSS pixels) as far as the page goes, at `scale` or, for a view too large for one picture,
    /// the largest one that fits. The part drawn last is used again while it holds the view.
    fn show<T>(&self, view: [f64; 4], scale: f64, call: impl FnOnce(&Shown) -> T) -> Result<T, String> {
        self.follow_fonts();
        let page = self.shown_size();
        let viewport = (self.options.width, self.options.height);
        let area = if page == viewport {
            // A page its viewport holds is drawn whole.
            [0, 0, page.0, page.1]
        } else {
            // One pixel more than the view covers: a reduced picture averages up to the next.
            let side = |from: f64, to: f64, page: u32| {
                let from = (from.floor().max(0.0) as u32).min(page - 1);
                (from, (to.ceil().max(0.0) as u32).saturating_add(1).clamp(from + 1, page))
            };
            let ((left, right), (top, bottom)) = (side(view[0], view[2], page.0), side(view[1], view[3], page.1));
            [left, top, right, bottom]
        };
        let (width, height) = (f64::from(area[2] - area[0]), f64::from(area[3] - area[1]));
        let most = (MAX_PICTURE_SIDE / width.max(height)).min((MAX_PIXELS as f64 / (width * height)).sqrt());
        // Just under it, so that rounding a side up stays within the limit.
        let scale = if scale <= most { scale } else { most * 0.999 };
        if !self.cache.borrow().as_ref().is_some_and(|shown| shown.holds(area, scale)) {
            let frame = self.with_session(|session| {
                if page == viewport {
                    session.frame(scale)
                } else {
                    session.area_frame([area[0], area[1], area[2] - area[0], area[3] - area[1]], scale)
                }
            })?;
            self.cache.replace(Some(Shown { frame, scale, area }));
        }
        let cache = self.cache.borrow();
        Ok(call(cache.as_ref().ok_or("render cache is unavailable")?))
    }

    /// [`KitDocument::render`](kition_kit::KitDocument::render).
    pub(crate) fn render_view(&self, x: f64, y: f64, scale: f64, width: u32, height: u32) -> Result<Vec<u8>, String> {
        let view = [x, y, x + f64::from(width) / scale, y + f64::from(height) / scale];
        self.show(view, scale.max(1.0), |shown| {
            let (left, top) = shown.origin();
            raster::render(shown.raster(), x * shown.scale - left, y * shown.scale - top, scale / shown.scale, width, height)
        })
    }

    /// [`KitDocument::render_area`](kition_kit::KitDocument::render_area).
    pub(crate) fn render_reduced(&self, area: [i32; 4], width: u32, height: u32) -> Result<Vec<u8>, String> {
        self.show(area.map(f64::from), 1.0, |shown| {
            let (left, top) = shown.origin();
            let at = |side: i32, origin: f64| (f64::from(side) * shown.scale - origin).round() as i32;
            let [x0, y0, x1, y1] = area;
            raster::render_area(shown.raster(), at(x0, left), at(y0, top), at(x1, left), at(y1, top), width, height)
        })
    }
}
