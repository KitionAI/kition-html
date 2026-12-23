//! Elements of the rendered page by their CSS path: the element that names each resource, and the
//! part of the page around one element. A path is made of tags, and of positions where a parent has
//! more than one of a tag (`html > body > img:nth-of-type(2)`), so it names one element of the page
//! as it is now, scripts included.
use crate::{Rendered, Session};
use blitz_dom::{BaseDocument, CopyStyleGetters as _, Document as _, NodeId};
use std::collections::BTreeMap;

/// The room drawn around an element, in CSS pixels: what is beside it says where it is.
const MARGIN: f64 = 16.0;
/// The longest side and the most pixels a picture may have, as for a whole page.
const MAX_SIDE: f64 = 16384.0;
const MAX_PIXELS: f64 = 16_777_216.0;

/// The most of a page one picture shows, in CSS pixels: three viewports of an agent's 640 x 480 wide
/// and six high. Beyond it the text of a picture a model looks at would be too small to read.
pub const PAGE_LIMIT: (u32, u32) = (1920, 2880);

/// What a picture shows.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Part<'a> {
    /// The page's viewport, as the editor shows it.
    Viewport,
    /// The page from its top-left corner to the end of its content.
    Page,
    /// The first element a CSS selector names, with what is around it.
    Element(&'a str),
    /// A part of the page, wherever on it.
    Area(Region),
}

/// A part of the page, in whole CSS pixels from its top-left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Region {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// The element among its parent's children, as `tag` or `tag:nth-of-type(n)`, and its parent.
fn step(dom: &BaseDocument, id: NodeId) -> Option<(String, Option<NodeId>)> {
    let node = dom.get_node(id)?;
    let name = &node.element_data()?.name.local;
    let position = match node.parent.and_then(|parent| dom.get_node(parent)) {
        Some(parent) => {
            let same = |child: &&NodeId| dom.get_node(**child).and_then(|node| node.element_data()).is_some_and(|it| it.name.local == *name);
            let alike: Vec<NodeId> = parent.children.iter().filter(same).copied().collect();
            (alike.len() > 1).then(|| alike.iter().position(|child| *child == id)).flatten()
        }
        None => None,
    };
    let step = position.map_or_else(|| name.to_string(), |position| format!("{}:nth-of-type({})", &**name, position + 1));
    Some((step, node.parent))
}

fn path(dom: &BaseDocument, id: NodeId) -> Option<String> {
    let (first, mut above) = step(dom, id)?;
    let mut steps = vec![first];
    while let Some((step, parent)) = above.and_then(|id| step(dom, id)) {
        steps.push(step);
        above = parent;
    }
    steps.reverse();
    Some(steps.join(" > "))
}

/// Whether the page draws the element at all: neither it nor anything it is in is `display: none`.
fn drawn(dom: &BaseDocument, id: NodeId) -> bool {
    let mut at = Some(id);
    while let Some(node) = at.and_then(|id| dom.get_node(id)) {
        if node.is_element() && node.primary_styles().is_none_or(|styles| styles.clone_display().is_none()) {
            return false;
        }
        at = node.parent;
    }
    true
}

impl Session {
    /// The drawn elements that name a file (`src`, `data`, `poster`): the file's address, as
    /// `resource-unavailable` gives it, to the CSS path of the first element that names it. A file
    /// only a stylesheet or an element that is not drawn names (`link`, `script`) is not here.
    pub fn elements_naming_files(&mut self) -> Result<BTreeMap<String, String>, String> {
        self.settle()?;
        let dom = self.document.inner();
        let named = dom.query_selector_all("[src], [data], [poster]").map_err(|_| "element query failed")?;
        let mut found = BTreeMap::new();
        for id in named {
            let Some(node) = dom.get_node(id) else { continue };
            let Some(element) = node.element_data() else { continue };
            for attribute in element.attrs.iter().filter(|it| matches!(&*it.name.local, "src" | "data" | "poster")) {
                let Ok(url) = dom.base_url().join(attribute.value.trim()) else { continue };
                if url.scheme() == "data" || found.contains_key(url.as_str()) || !drawn(&dom, id) {
                    continue;
                }
                if let Some(path) = path(&dom, id) {
                    found.insert(url.to_string(), path);
                }
            }
        }
        Ok(found)
    }

    /// The first element `selector` names, drawn at `scale` with a margin around it, wherever on
    /// the page it is; an element larger than a picture may be is cut at the right and the bottom.
    pub fn element_frame(&mut self, selector: &str, scale: f64) -> Result<Rendered, String> {
        self.paint(scale, Part::Element(selector))
    }

    /// The page as laid out in its viewport, drawn at `scale` to the end of its content: at least
    /// the viewport, at most [`PAGE_LIMIT`] (or the viewport, when it is larger).
    pub fn page_frame(&mut self, scale: f64) -> Result<Rendered, String> {
        self.paint(scale, Part::Page)
    }

    /// The size of the page's content in CSS pixels, at least its viewport's.
    pub fn page_size(&mut self) -> Result<(u32, u32), String> {
        self.settle()?;
        Ok(self.content_size())
    }

    /// [`page_size`](Self::page_size) of the page as it is laid out now.
    fn content_size(&self) -> (u32, u32) {
        let dom = self.document.inner();
        let layout = *dom.root_element().final_layout();
        let side = |own: f32, reach: f32, least: u32| {
            let content = f64::from(own.max(reach)).ceil();
            if content.is_finite() { (content.clamp(0.0, f64::from(u32::MAX)) as u32).max(least) } else { least }
        };
        (
            side(layout.size.width, layout.scrollable_overflow_rect.right, self.options.width),
            side(layout.size.height, layout.scrollable_overflow_rect.bottom, self.options.height),
        )
    }

    /// The part of the page [`page_frame`](Self::page_frame) draws.
    pub(crate) fn page_region(&self) -> Region {
        let (width, height) = self.content_size();
        let side = |content: u32, limit: u32, viewport: u32| f64::from(content.min(limit.max(viewport)));
        Region { x: 0.0, y: 0.0, width: side(width, PAGE_LIMIT.0, self.options.width), height: side(height, PAGE_LIMIT.1, self.options.height) }
    }

    /// The part of the page [`element_frame`](Self::element_frame) draws.
    pub(crate) fn region(&self, selector: &str, scale: f64) -> Result<Region, String> {
        let dom = self.document.inner();
        let id = dom
            .query_selector(selector)
            .map_err(|_| format!("invalid-params: file.render: `{selector}` is not a CSS selector"))?
            .ok_or_else(|| format!("not-found: file.render: no element of the page is `{selector}`"))?;
        let rect = dom.get_client_bounding_rect(id).filter(|_| drawn(&dom, id));
        let rect = rect.ok_or_else(|| format!("not-found: file.render: the page does not draw `{selector}`"))?;
        let (right, bottom) = (rect.x + rect.width + MARGIN, rect.y + rect.height + MARGIN);
        if ![rect.x, rect.y, right, bottom].iter().all(|side| side.is_finite()) || right < 1.0 || bottom < 1.0 {
            return Err(format!("not-found: file.render: `{selector}` is outside the page"));
        }
        let (x, y) = ((rect.x - MARGIN).max(0.0).floor(), (rect.y - MARGIN).max(0.0).floor());
        let side = MAX_SIDE / scale;
        let width = (right.ceil() - x).clamp(1.0, side.floor());
        let height = (bottom.ceil() - y).clamp(1.0, side.min(MAX_PIXELS / (width * scale * scale)).floor().max(1.0));
        Ok(Region { x, y, width, height })
    }
}
