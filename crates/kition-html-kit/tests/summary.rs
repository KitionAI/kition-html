//! A page is summed up by what is in it, not by the size it is laid out in.
#![allow(clippy::unwrap_used)]

use kition_html_kit::HtmlDocument;
use kition_kit::KitDocument;

// regressions/issue-summary-is-a-size
#[test]
fn a_page_is_summed_up_by_what_is_in_it() {
    assert_eq!(HtmlDocument::create("New.html", 640, 480).unwrap().summary(), "empty");
    let page = |source: &str| HtmlDocument::open("Page.html", source.as_bytes()).unwrap().summary();
    assert_eq!(page("<title>Spring fair</title>\n<h1>Spring fair</h1>\n<p>Saturday</p>"), "Spring fair: 3 lines of HTML");
    assert_eq!(page("<p>Saturday</p>"), "1 line of HTML");
}
