//! Inter for the tests that draw text: a test has no host that brings the kit's fonts.

use std::sync::Once;

/// Gives this process Inter, once, before its first page.
pub fn give_inter() {
    static GIVEN: Once = Once::new();
    GIVEN.call_once(|| {
        let inter = include_bytes!("../../../../conformance/assets/Inter-Variable.ttf");
        assert_eq!(kition_html_engine::package::add("inter/Inter-Variable.ttf", inter), 1);
    });
}
