//! The export clock starts at page load and is separate from the running preview.
#![allow(clippy::unwrap_used)]
use kition_html_kit::HtmlDocument;
use kition_kit::KitDocument;
use kition_media_playback::VideoClock;
use serde_json::json;

#[test]
fn movie_has_its_own_timer_and_preserves_preview() {
    let html = br#"<!doctype html><style>body{margin:0}div{width:64px;height:64px;background:red}</style><div></div><script>setTimeout(()=>document.querySelector('div').style.background='blue',400)</script>"#;
    let mut page = HtmlDocument::open("Page.html", html).unwrap();
    page.set_viewport(63, 47, false).unwrap();
    page.execute("preview.advance", json!({"duration":600})).unwrap();
    let preview = page.render_png().unwrap();
    let revision = page.revision();
    let bytes = page.export("mp4", &json!({"duration":1000,"fps":2})).unwrap();
    use base64::Engine as _;
    let command = page.execute("file.export", json!({"format":"mp4","duration":1000,"fps":2})).unwrap();
    assert_eq!(command["mime"], "video/mp4");
    let emitted = base64::engine::general_purpose::STANDARD.decode(command["data"].as_str().unwrap()).unwrap();
    assert_eq!(VideoClock::open(emitted.into()).unwrap().duration(), 1.);
    let mut video = VideoClock::open(bytes.into()).unwrap();
    assert_eq!(video.duration(), 1.);
    for (time, red, blue) in [(0., 255, 0), (0.5, 0, 255)] {
        let picture = video.at(time).unwrap();
        assert_eq!((picture.width, picture.height), (64, 48));
        let pixel = picture.rgba.as_chunks::<4>().0.get(16 * 64 + 16).unwrap();
        assert!(pixel.first().is_some_and(|v| v.abs_diff(red) <= 8) && pixel.get(2).is_some_and(|v| v.abs_diff(blue) <= 8), "{pixel:?}");
    }
    assert_eq!(page.render_png().unwrap(), preview);
    assert_eq!(page.revision(), revision);
    assert!(!page.dirty());
    assert_eq!(page.save(None).unwrap(), html);
    for invalid in [json!({"fps":0}), json!({"fps":60.5}), json!({"duration":60001}), json!({"path":"other.html"})] {
        assert!(page.export("mp4", &invalid).is_err());
    }
}
