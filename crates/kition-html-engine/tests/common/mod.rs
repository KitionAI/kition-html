//! What the renderer's tests draw text with.

use kition_html_engine::Resources;

/// The files of a page that brings Inter itself: a test has no host that brings the kit's fonts.
pub fn with_inter() -> Resources {
    Resources::from([("/assets/Inter-Variable.ttf".into(), include_bytes!("../../../../conformance/assets/Inter-Variable.ttf").to_vec())])
}
