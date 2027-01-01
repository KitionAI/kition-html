//! The export clock starts at page load and is separate from the running preview.
#![allow(clippy::unwrap_used)]
mod common;

use kition_html_kit::HtmlDocument;
use kition_kit::KitDocument;
use kition_media_playback::VideoClock;
use serde_json::json;

#[test]
fn movie_has_its_own_timer_and_preserves_preview() {
    common::give_inter();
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

#[test]
fn movie_script_reports_the_first_failure_between_pictures() {
    common::give_inter();
    let html = br#"<body style="background:red"><script>
      setTimeout(() => { throw new Error('z-first') }, 400)
      setTimeout(() => { throw new Error('a-second') }, 410)
      setTimeout(() => document.body.style.background = 'blue', 420)
    </script>"#;
    let mut page = HtmlDocument::open("Page.html", html).unwrap();
    page.set_viewport(64, 48, false).unwrap();
    let preview = page.render_png().unwrap();
    let revision = page.revision();
    let error = page.export("mp4", &json!({"duration":1000,"fps":2})).map(|_| ()).unwrap_err();
    assert!(error.contains("MP4 at 500 ms") && error.contains("page time 400 ms"), "{error}");
    assert!(error.contains("z-first") && !error.contains("a-second"), "{error}");
    assert_eq!(page.execute("file.export", json!({"format":"mp4","duration":1000,"fps":2})).unwrap_err(), error);
    assert_eq!(page.render_png().unwrap(), preview);
    assert_eq!(page.revision(), revision);
    assert!(!page.dirty());
    page.execute("preview.advance", json!({"duration":500})).unwrap();
    assert_ne!(page.render_png().unwrap(), preview);
    let short = page.export("mp4", &json!({"duration":500,"fps":2})).unwrap();
    assert_eq!(VideoClock::open(short.into()).unwrap().duration(), 0.5);
}

#[test]
fn movie_script_reports_unhandled_rejections_between_pictures() -> Result<(), String> {
    for (source, page_time, picture, reason) in [
        ("<script>Promise.reject(new Error('at load'))</script>", 0, 0, "at load"),
        ("<script>let p = Promise.reject('caught'); Promise.reject('first'); Promise.reject('later'); p.catch(() => {})</script>", 0, 0, "first"),
        ("<script>Promise.resolve().then(() => { throw Error('in then') })</script>", 0, 0, "in then"),
        ("<script>requestAnimationFrame(async () => { throw Error('in animation') })</script>", 0, 0, "in animation"),
        (
            "<script>setTimeout(async () => { await 0; throw Error('in timer') }, 250); setTimeout(() => { throw Error('later') }, 260)</script>",
            250,
            500,
            "in timer",
        ),
        ("<script type=module>await new Promise(resolve => setTimeout(resolve, 250)); throw Error('in module')</script>", 250, 500, "in module"),
    ] {
        let mut page = HtmlDocument::open("Page.html", source.as_bytes())?;
        page.set_viewport(32, 32, false)?;
        let error = page.export("mp4", &json!({"duration":1000,"fps":2})).map(|_| ()).unwrap_err();
        assert!(error.contains(&format!("MP4 at {picture} ms")) && error.contains(&format!("page time {page_time} ms")), "{error}");
        assert!(error.contains(reason) && !error.contains("later"), "{error}");
    }
    Ok(())
}

#[test]
fn movie_script_allows_handled_rejections_and_keeps_module_errors() -> Result<(), String> {
    let source = br#"<script>
      Promise.reject('handled').catch(() => {})
      const p = Promise.reject('handled in a microtask')
      queueMicrotask(() => p.catch(() => {}))
      Promise.allSettled([Promise.reject('observed')])
      Promise.race([Promise.resolve(), Promise.reject('lost')])
      import('./missing.js').catch(() => {})
      setTimeout(() => Promise.reject('after the cut'), 501)
    </script>"#;
    let mut page = HtmlDocument::open("Page.html", source)?;
    page.set_viewport(32, 32, false)?;
    let bytes = page.export("mp4", &json!({"duration":1000,"fps":2}))?;
    assert_eq!(VideoClock::open(bytes.into()).unwrap().duration(), 1.0);
    let source = br#"<script type=module>Promise.reject('secondary'); throw Error('module failure')</script>"#;
    let mut page = HtmlDocument::open("Page.html", source)?;
    page.set_viewport(32, 32, false)?;
    let error = page.export("mp4", &json!({"duration":1})).map(|_| ()).unwrap_err();
    assert!(error.contains("module failure") && error.contains("document.html") && !error.contains("secondary"), "{error}");
    Ok(())
}

#[test]
fn movie_script_fast_intervals_keep_the_first_affected_picture() -> Result<(), String> {
    let source = br#"<script>
      setInterval(() => {}, 1)
      setTimeout(() => { throw Error('quarter second') }, 250)
    </script>"#;
    let mut page = HtmlDocument::open("Page.html", source)?;
    page.set_viewport(32, 32, false)?;
    for (fps, picture) in [(2, 500), (3, 333), (4, 250), (24, 250)] {
        let error = page.export("mp4", &json!({"duration":1000,"fps":fps})).map(|_| ()).unwrap_err();
        assert!(error.contains(&format!("MP4 at {picture} ms")) && error.contains("page time 250 ms") && error.contains("quarter second"), "{error}");
    }
    Ok(())
}

#[test]
fn movie_script_reports_only_timers_left_due_at_the_limit() -> Result<(), String> {
    let source = br#"<script>
      function again() { setTimeout(again, 0) }
      setTimeout(again, 17)
    </script>"#;
    let mut page = HtmlDocument::open("Page.html", source)?;
    page.set_viewport(32, 32, false)?;
    let error = page.export("mp4", &json!({"duration":1000,"fps":2})).map(|_| ()).unwrap_err();
    assert!(error.contains("MP4 at 500 ms") && error.contains("page time 17 ms") && error.contains("timer limit"), "{error}");
    page.execute("preview.advance", json!({"duration":500}))?;
    assert!(page.check().iter().any(|d| d.code == "html.javascript-timer-limit"));
    // One callback more than the per-step limit, all with the same deadline.
    let source = br#"<script>for (let i = 0; i < 16385; i++) setTimeout(() => {}, 30)</script>"#;
    let mut page = HtmlDocument::open("Page.html", source)?;
    page.set_viewport(32, 32, false)?;
    let error = page.export("mp4", &json!({"duration":1000,"fps":2})).map(|_| ()).unwrap_err();
    assert!(error.contains("MP4 at 500 ms") && error.contains("page time 30 ms") && error.contains("timer limit"), "{error}");
    // The 128th batch leaves no work due. The preview's diagnostic alone is not a failure.
    let source = br#"<script>
      let n = 0
      function next() {
        if (++n < 128) setTimeout(next, 0)
        else clearTimeout(setTimeout(() => { throw Error('cancelled') }, 0))
      }
      setTimeout(next, 17)
    </script>"#;
    let mut page = HtmlDocument::open("Page.html", source)?;
    page.set_viewport(32, 32, false)?;
    page.export("mp4", &json!({"duration":1000,"fps":2}))?;
    Ok(())
}

#[test]
fn movie_script_stops_at_the_last_picture() {
    common::give_inter();
    let html = br#"<style>body{margin:0;background:red}</style><body><script>
      requestAnimationFrame(() => document.body.style.background = 'lime')
      setTimeout(() => document.body.style.background = 'blue', 500)
      setTimeout(() => { throw new Error('after the cut') }, 501)
    </script>"#;
    let mut page = HtmlDocument::open("Page.html", html).unwrap();
    page.set_viewport(64, 48, false).unwrap();
    let bytes = page.export("mp4", &json!({"duration":1000,"fps":2})).unwrap();
    let mut video = VideoClock::open(bytes.into()).unwrap();
    for (time, channel) in [(0., 1), (0.5, 2)] {
        let picture = video.at(time).unwrap();
        assert!(picture.rgba.get(channel).is_some_and(|v| *v > 240), "{time}");
    }
    let error = page.export("mp4", &json!({"duration":1001,"fps":2})).map(|_| ()).unwrap_err();
    assert!(error.contains("MP4 at 1000 ms") && error.contains("page time 501 ms") && error.contains("after the cut"), "{error}");
}

#[test]
fn movie_script_measures_and_finds_files_on_the_movie_clock() {
    let html = br#"<style>body{margin:0}div{height:700px}</style><div></div><script>
      requestAnimationFrame(() => document.querySelector('div').style.height = '2880px')
      setTimeout(() => document.querySelector('div').style.backgroundImage = 'url(later.png)', 501)
    </script>"#;
    let page = HtmlDocument::open("Page.html", html).unwrap();
    assert_eq!(page.height(), 2880, "the preview includes the first animation callback");
    assert_eq!(page.movie_pictures().unwrap(), 325, "and so does the movie, at 640 by 2880");
    assert!(page.movie_missing(&json!({"duration":1000,"fps":2})).unwrap().is_empty());
    assert_eq!(page.movie_missing(&json!({"duration":1001,"fps":2})).unwrap(), ["/cases/later.png"]);
}

#[test]
fn movie_script_refuses_a_failed_first_picture() {
    for (script, time, reason) in [
        ("throw new Error('at load')", 0, "at load"),
        ("window.onload = () => { throw new Error('load event') }", 0, "load event"),
        ("while (true) {}", 0, "RuntimeLimitError"),
    ] {
        let html = format!("<script>{script}</script>");
        let mut page = HtmlDocument::open("Page.html", html.as_bytes()).unwrap();
        page.set_viewport(64, 48, false).unwrap();
        let error = page.export("mp4", &json!({"duration":1})).map(|_| ()).unwrap_err();
        assert!(error.contains("MP4 at 0 ms") && error.contains(&format!("page time {time} ms")) && error.contains(reason), "{error}");
    }
}

#[test]
fn movie_script_spends_the_session_budget_across_animation_callbacks() {
    // Each callback stays below the loop limit. Together they exhaust the instruction budget.
    let html = br#"<script>
      let angle = 0
      function spin() {
        for (let i = 0; i < 20000; ++i) angle += 0.01
        requestAnimationFrame(spin)
      }
      requestAnimationFrame(spin)
    </script>"#;
    let mut page = HtmlDocument::open("Page.html", html).unwrap();
    page.set_viewport(64, 48, false).unwrap();
    let error = page.export("mp4", &json!({"duration":1500,"fps":2})).map(|_| ()).unwrap_err();
    assert!(error.contains("instruction budget was exhausted") && error.contains("timer callback"), "{error}");
    assert!(!error.contains("MP4 at 0 ms"), "{error}");
}

fn tone() -> Vec<u8> {
    use kition_media_assembly::{Wave, wave};
    let pcm: Vec<u8> = (0..12000).flat_map(|i| (0.36 * (i as f64 * 0.12).sin()).to_le_bytes()).collect();
    let mut out = Vec::new();
    wave(pcm.as_slice(), &mut out, Wave { channels: 1, sample_rate: 48000, bits: 16 }).unwrap();
    out
}

#[test]
fn movie_sound_follows_autoplay_loop_and_mute() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use kition_media_assembly::{Format, SampleOptions, samples};
    let html = format!(
        r#"<audio muted autoplay src="absent.wav"></audio><audio src="click.wav"></audio>
        <audio autoplay loop><source src="data:audio/wav;base64,{}"></audio>"#,
        STANDARD.encode(tone())
    );
    let mut page = HtmlDocument::open("Page.html", html.as_bytes()).unwrap();
    page.set_viewport(64, 48, false).unwrap();
    let options = json!({"fps":4,"duration":500});
    let mut pcm = Vec::new();
    let movie = page.export("mp4", &options).unwrap();
    let info = samples(movie, SampleOptions { format: Format::F32le, ..Default::default() }, &mut pcm).unwrap();
    assert_eq!((info.track_count, info.frames), (2, 24000));
    let frames = pcm.as_chunks::<4>().0;
    for half in frames.as_chunks::<24000>().0 {
        assert!(half.iter().copied().map(f32::from_le_bytes).any(|x| x.abs() > 0.1));
    }
    assert_eq!(page.save(None).unwrap(), html.as_bytes());
    let mut silent = HtmlDocument::open("Silent.html", b"<audio muted autoplay src='ignored.wav'></audio>").unwrap();
    silent.set_viewport(64, 48, false).unwrap();
    let movie = silent.export("mp4", &options).unwrap();
    assert_eq!(samples(movie, SampleOptions::default(), std::io::sink()).unwrap().track_count, 1);
}

#[test]
fn movie_sound_uses_only_supplied_resources() {
    use kition_media_assembly::{Format, Mix, MovieWriter, RawFrames, SampleOptions, samples};
    let mut out = std::io::Cursor::new(Vec::new());
    let spec = RawFrames { size: [32, 32], fps: 8, count: 2, rgba: false, quality: 16 };
    let mut writer = MovieWriter::new(&mut out, &spec, Some(Mix::Wav { wav: tone().into(), bitrate: None })).unwrap();
    for v in [32, 170] {
        writer.push(&[v; 32 * 32 * 3]).unwrap();
    }
    writer.finish().unwrap();
    let mut page = HtmlDocument::open("Page.html", b"<video autoplay src='sound.mp4'></video>").unwrap();
    page.set_viewport(64, 48, false).unwrap();
    let opts = json!({"fps":4,"duration":250});
    assert!(page.export("mp4", &opts).is_err());
    assert_eq!(page.missing_resources(), ["/cases/sound.mp4"]);
    page.set_resource("/cases/sound.mp4".into(), out.into_inner()).unwrap();
    assert!(page.missing_resources().is_empty());
    let movie = page.export("mp4", &opts).unwrap();
    let report = samples(movie, SampleOptions { format: Format::F32le, ..Default::default() }, std::io::sink()).unwrap();
    assert_eq!(report.frames, 12000);
    assert!(report.true_peak_dbtp.unwrap() > -20.);
    let remote = HtmlDocument::open("Remote.html", b"<audio autoplay src='https://example.org/music.wav'></audio>").unwrap();
    assert!(remote.export("mp4", &opts).is_err());
}

/// A page that asks for a picture and a script at once and for another picture after 400 ms.
const ASKING: &str = r#"<!doctype html><style>body{margin:0}div{width:64px;height:64px;background:red}.late{background-image:url(late.png)}</style><div></div><img src="pics/one%20dot.png?v=2"><script src="page.js"></script><script>const box=document.querySelector('div');let clicks=0;box.onclick=()=>{box.style.background=++clicks===2?'lime':'black'};setTimeout(()=>box.className='late',400)</script>"#;

#[test]
fn a_movie_names_the_files_it_asks_for_while_it_runs() {
    common::give_inter();
    let page = HtmlDocument::open("Page.html", ASKING.as_bytes()).unwrap();
    let missing = |options: serde_json::Value| page.movie_missing(&options).unwrap();
    assert_eq!(missing(json!({"duration":1000,"fps":2})), ["/cases/late.png", "/cases/page.js", "/cases/pics/one%20dot.png"]);
    assert_eq!(missing(json!({"duration":300,"fps":10})), ["/cases/page.js", "/cases/pics/one%20dot.png"], "a movie that ends before it asks");
    assert!(page.movie_missing(&json!({"duration":60001})).is_err());
}

#[test]
fn a_file_handed_over_for_a_movie_leaves_the_preview_running() {
    common::give_inter();
    let mut page = HtmlDocument::open("Page.html", ASKING.as_bytes()).unwrap();
    page.set_viewport(64, 48, false).unwrap();
    let click = json!({"x":4,"y":4});
    page.execute("preview.click", click.clone()).unwrap();
    let (preview, asked) = (page.render_png().unwrap(), page.missing_resources());
    let options = json!({"duration":1000,"fps":2});
    let blue = "document.querySelector('div').setAttribute('style','background-color:blue')";
    page.set_movie_file("/cases/page.js".into(), blue.into()).unwrap();
    assert_eq!(page.movie_missing(&options).unwrap(), ["/cases/late.png", "/cases/pics/one%20dot.png"], "it is not asked for again");
    let first = |page: &HtmlDocument| {
        let mut video = VideoClock::open(page.export("mp4", &options).unwrap().into()).unwrap();
        let picture = video.at(0.).unwrap();
        *picture.rgba.as_chunks::<4>().0.get(16 * 64 + 16).unwrap()
    };
    let shown = first(&page);
    assert!(shown[0] < 32 && shown[2] > 224, "the movie runs the script it was given: {shown:?}");
    assert_eq!(page.render_png().unwrap(), preview, "the preview is as the click left it");
    assert_eq!(page.missing_resources(), asked);
    page.execute("preview.click", click).unwrap();
    assert_ne!(page.render_png().unwrap(), preview, "and its script goes on from there");
    page.forget_movie_files();
    let shown = first(&page);
    assert!(shown[0] > 224 && shown[2] < 32, "{shown:?}");
    assert_eq!(page.movie_missing(&options).unwrap().len(), 3);
    for name in ["/dot.png", "/cases/../dot.png", "https://example.org/dot.png"] {
        assert!(page.set_movie_file(name.into(), Vec::new()).is_err(), "{name} is refused");
    }
    let asset = format!("kition-asset:{}", "0".repeat(64));
    assert!(page.set_movie_file(asset, b"other bytes".to_vec()).is_err());
}

#[test]
fn movie_script_settles_each_timer_before_the_next_one_at_the_same_time() -> Result<(), String> {
    for (callbacks, reason) in [
        ("let p; setTimeout(() => p = Promise.reject('first'), 100); setTimeout(() => p.catch(() => {}), 100)", "first"),
        ("setTimeout(async () => { await 0; throw Error('earlier') }, 100); setTimeout(() => { throw Error('later') }, 100)", "earlier"),
    ] {
        let mut page = HtmlDocument::open("Page.html", format!("<script>{callbacks}</script>").as_bytes())?;
        page.set_viewport(32, 32, false)?;
        let error = page.export("mp4", &json!({"duration":300,"fps":4})).map(|_| ()).unwrap_err();
        assert!(error.contains("MP4 at 250 ms") && error.contains("page time 100 ms") && error.contains(reason), "{error}");
    }
    Ok(())
}

#[test]
fn movie_script_can_cancel_another_due_timer_in_a_microtask() -> Result<(), String> {
    let script = br#"<script>
        setTimeout(() => {
            const p = Promise.reject('caught')
            queueMicrotask(() => { p.catch(() => {}); clearTimeout(second) })
        }, 100)
        const second = setTimeout(() => { throw Error('cancelled') }, 100)
        requestAnimationFrame(() => queueMicrotask(() => cancelAnimationFrame(frame)))
        const frame = requestAnimationFrame(() => { throw Error('cancelled frame') })
    </script>"#;
    let mut page = HtmlDocument::open("Page.html", script)?;
    page.set_viewport(32, 32, false)?;
    page.export("mp4", &json!({"duration":300,"fps":4}))?;
    Ok(())
}

#[test]
fn movie_script_reports_invalid_inputs_even_without_a_callback() -> Result<(), String> {
    for (source, reason) in [
        ("<script src='data:text/javascript;base64,/w=='></script>", "UTF-8"),
        ("<script type=module src='data:text/javascript;base64,/w=='></script>", "UTF-8"),
        ("<script src='data:text/javascript;base64,!'></script>", "encoding"),
        ("<script type=importmap>not json</script>", "import map"),
    ] {
        let mut page = HtmlDocument::open("Page.html", source.as_bytes())?;
        page.set_viewport(32, 32, false)?;
        let error = page.export("mp4", &json!({"duration":1})).map(|_| ()).unwrap_err();
        assert!(error.contains("MP4 at 0 ms") && error.contains("page time 0 ms") && error.contains(reason), "{error}");
    }
    Ok(())
}

#[test]
fn movie_script_keeps_the_fractional_time_of_a_callback() -> Result<(), String> {
    let mut page = HtmlDocument::open("Page.html", br#"<script>setTimeout(() => {throw Error('early')}, 0.875)</script>"#)?;
    page.set_viewport(32, 32, false)?;
    let error = page.export("mp4", &json!({"duration":300,"fps":4})).map(|_| ()).unwrap_err();
    assert!(error.contains("MP4 at 250 ms") && error.contains("page time 0.875 ms"), "{error}");
    Ok(())
}

#[test]
fn movie_script_distinguishes_an_invalid_file_from_one_still_needed() -> Result<(), String> {
    let mut page = HtmlDocument::open("Page.html", br#"<script src="page.js"></script>"#)?;
    page.set_viewport(32, 32, false)?;
    let options = json!({"duration":1});
    let name = "/cases/page.js";
    assert_eq!(page.movie_missing(&options)?, [name]);
    for (bytes, reason) in [(vec![0xff], "UTF-8"), (vec![b' '; 1024 * 1024 + 1], "1 MiB")] {
        page.set_movie_file(name.into(), bytes)?;
        assert!(page.movie_missing(&options)?.is_empty());
        let error = page.export("mp4", &options).map(|_| ()).unwrap_err();
        assert!(error.contains("page time 0 ms") && error.contains(name) && error.contains(reason), "{error}");
    }
    page.set_movie_file(name.into(), b"void 0".to_vec())?;
    page.export("mp4", &options)?;
    Ok(())
}

#[test]
fn movie_script_reports_handler_lookup_errors_at_dispatch_time() -> Result<(), String> {
    for (body, script, page_time, picture, reason) in [
        ("", "Object.defineProperty(window, 'onload', {get() { throw Error('load lookup') }})", 0, 0, "load lookup"),
        (
            "",
            "const b = document.createElement('button')
             Object.defineProperty(b, 'onclick', {get() { throw Error('click lookup') }})
             setTimeout(() => b.click(), 125)",
            125,
            250,
            "click lookup",
        ),
        (
            "<body onload='void 0'>",
            "let reads = 0
             Object.defineProperty(window, 'onload', {get() { if (++reads === 1) throw Error('body lookup') }})",
            0,
            0,
            "body lookup",
        ),
    ] {
        let mut page = HtmlDocument::open("Page.html", format!("{body}<script>{script}</script>").as_bytes())?;
        page.set_viewport(32, 32, false)?;
        let error = page.export("mp4", &json!({"duration":500,"fps":4})).map(|_| ()).unwrap_err();
        assert!(
            error.contains(&format!("MP4 at {picture} ms")) && error.contains(&format!("page time {page_time} ms")) && error.contains(reason),
            "{error}"
        );
    }
    Ok(())
}

#[test]
fn movie_script_drains_load_jobs_even_when_no_handler_is_returned() -> Result<(), String> {
    for script in [
        "Object.defineProperty(window, 'onload', {get() { Promise.reject('failed at load'); return null }})",
        "Object.defineProperty(window, 'onload', {get() { queueMicrotask(() => { throw Error('failed at load') }) }})
         setTimeout(() => {}, 125)",
        "let failure
         Object.defineProperty(window, 'onDOMContentLoaded', {get() { failure = Promise.reject('failed at load') }})
         window.onload = () => failure.catch(() => {})",
    ] {
        let mut page = HtmlDocument::open("Page.html", format!("<script>{script}</script>").as_bytes())?;
        page.set_viewport(32, 32, false)?;
        let error = page.export("mp4", &json!({"duration":500,"fps":4})).map(|_| ()).unwrap_err();
        assert!(error.contains("MP4 at 0 ms") && error.contains("page time 0 ms") && error.contains("failed at load"), "{error}");
    }
    Ok(())
}

#[test]
fn movie_script_keeps_a_nested_dispatch_in_the_callers_task() -> Result<(), String> {
    let html = br#"<script>
        Object.defineProperty(window, 'onload', {get() {
            const p = Promise.reject('handled')
            queueMicrotask(() => p.catch(() => {}))
            return null
        }})
        const button = document.createElement('button')
        let failure
        button.onclick = () => { failure = Promise.reject('caught after dispatch') }
        setTimeout(() => { button.click(); failure.catch(() => {}) }, 125)
    </script>"#;
    let mut page = HtmlDocument::open("Page.html", html)?;
    page.set_viewport(32, 32, false)?;
    page.export("mp4", &json!({"duration":500,"fps":4}))?;
    Ok(())
}
