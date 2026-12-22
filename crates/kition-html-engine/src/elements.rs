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
        self.paint(scale, Some(selector))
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
