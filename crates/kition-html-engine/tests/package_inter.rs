//! In a page Inter is a file of the kit's package, as the other faces are (Kition platform E9c): it is
//! asked for whatever the page holds, nothing else is before it came, and with it a page is drawn as
//! where Inter is built in.

use kition_html_engine::{RenderOptions, Resources, default_resources, package, render};

const INTER: &str = "Inter-Variable.ttf";
const PAGE: &str = "<!doctype html><style>body{margin:8px;font:24px/32px sans-serif}b{font-family:serif}</style><p>Quarterly <b>report</b> 2026</p>";

fn pixels(resources: Resources) -> Vec<u8> {
    let options = RenderOptions { width: 320, height: 80, ..RenderOptions::default() };
    render(PAGE, resources, &options).unwrap().rgba
}

#[test]
fn a_page_without_inter_built_in_asks_for_it_and_is_then_drawn_alike() {
    let built_in = pixels(default_resources());
    package::as_in_a_page_without_inter();
    assert_eq!(package::wanted(), [INTER], "every page needs it");
    let before = pixels(Resources::new());
    assert!(before != built_in);
    assert_eq!(package::wanted(), [INTER], "a page without any face does not ask for the others");
    let file = default_resources().into_values().next().unwrap();
    assert_eq!(package::add(INTER, &file), 1);
    assert!(package::wanted().is_empty());
    assert!(pixels(Resources::new()) == built_in, "the same pixels");
    assert!(package::wanted().is_empty(), "and it has every letter of this page");
}
