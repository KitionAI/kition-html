//! The page's clock: CSS animations and transitions, `requestAnimationFrame`'s time and
//! `performance.now()` move with it, and a page is drawn and pressed beyond its viewport.
use kition_html_engine::{RenderOptions, Resources, Session};

fn page(style: &str, script: &str) -> Result<Session, String> {
    let html = format!(
        "<!doctype html><style>body{{margin:0}}#box{{height:10px;background:#5645d4}}{style}</style><main id=stage><div id=box></div></main><script>const box=document.getElementById('box');{script}</script>"
    );
    Session::new(&html, Resources::new(), &RenderOptions { width: 320, height: 200, ..Default::default() })
}

/// The width of `#box` in the page as it is drawn now, and what the page reports.
fn width(session: &mut Session) -> Result<(f64, Vec<String>), String> {
    let frame = session.frame(1.0)?;
    let found = frame.geometry.iter().find(|item| item["id"] == "box").and_then(|item| item["width"].as_f64());
    Ok((found.ok_or("the box is drawn")?, frame.diagnostics))
}

fn near(session: &mut Session, wanted: f64) -> Result<(), String> {
    let (found, diagnostics) = width(session)?;
    if (found - wanted).abs() > 1.0 || !diagnostics.is_empty() {
        return Err(format!("the box is {found} wide, not {wanted}: {diagnostics:?}"));
    }
    Ok(())
}

#[test]
fn a_css_animation_runs_and_ends() -> Result<(), String> {
    let mut session = page("@keyframes grow{from{width:0}to{width:100px}}#box{animation:grow 1s linear forwards}", "")?;
    near(&mut session, 0.0)?;
    assert!(session.advance(250)?, "a running animation changes the page");
    near(&mut session, 25.0)?;
    session.advance(500)?;
    near(&mut session, 75.0)?;
    assert!(session.advance(500)?, "its end does too");
    near(&mut session, 100.0)?;
    assert!(!session.advance(500)?, "one that ended changes nothing more");
    near(&mut session, 100.0)
}

#[test]
fn a_finished_animation_keeps_what_it_fills_through_later_style_changes() -> Result<(), String> {
    let script = "setTimeout(()=>box.style.height='20px',616);setTimeout(()=>box.className='again',816)";
    let grow = "@keyframes grow{from{width:0}to{width:100px}}#box{width:40px;animation:grow .4s linear}";
    // Filled, it holds its last keyframe; not filled, the element has its own width again. Neither
    // starts a second time.
    for (fill, end) in [("#box{animation-fill-mode:forwards}", 100.0), ("", 40.0)] {
        let mut session = page(&format!("{grow}{fill}.again{{opacity:.5}}"), script)?;
        for (step, at, wanted) in [(200, 200, 50.0), (300, 500, end), (200, 700, end), (200, 900, end), (900, 1800, end)] {
            session.advance(step)?;
            near(&mut session, wanted).map_err(|error| format!("at {at} ms, {fill:?}: {error}"))?;
        }
    }
    // An animation the element no longer names lets go of it.
    let mut session =
        page(&format!("{grow}#box{{animation-fill-mode:forwards}}#box.none{{animation:none}}"), "setTimeout(()=>box.className='none',616)")?;
    session.advance(500)?;
    near(&mut session, 100.0)?;
    session.advance(500)?;
    near(&mut session, 40.0)
}

#[test]
fn a_script_leaves_a_css_animation_at_its_time() -> Result<(), String> {
    // Setting a style and reading a size both lay the page out in the middle of a script. Before,
    // that put the animation back to its start, and one that had ended stayed there.
    for script in [
        "const other=document.getElementById('other');const step=time=>{other.style.width=time/10+'px';requestAnimationFrame(step)};requestAnimationFrame(step)",
        "const step=()=>{box.getBoundingClientRect();box.offsetWidth;requestAnimationFrame(step)};requestAnimationFrame(step)",
    ] {
        let style = "@keyframes grow{from{width:0}to{width:100px}}#box{animation:grow .4s linear forwards}#other{height:10px;width:0}";
        let html = format!(
            "<!doctype html><style>body{{margin:0}}#box{{height:10px;background:#5645d4}}{style}</style><main id=stage><div id=box></div><div id=other></div></main><script>const box=document.getElementById('box');{script}</script>"
        );
        let mut session = Session::new(&html, Resources::new(), &RenderOptions { width: 320, height: 200, ..Default::default() })?;
        for step in 0..=20 {
            near(&mut session, f64::from(step * 50).min(400.0) / 4.0).map_err(|error| format!("at {} ms, {script}: {error}", step * 50))?;
            session.advance(50)?;
        }
    }
    Ok(())
}

#[test]
fn a_transition_starts_when_a_script_asks_and_runs() -> Result<(), String> {
    let mut session = page("#box{width:0;transition:width 1s linear}", "setTimeout(()=>box.style.width='100px',116)")?;
    near(&mut session, 0.0)?;
    assert!(session.advance(100)?);
    near(&mut session, 0.0)?;
    session.advance(500)?;
    near(&mut session, 50.0)?;
    session.advance(1000)?;
    near(&mut session, 100.0)
}

#[test]
fn a_frame_callback_gets_the_time_of_its_frame() -> Result<(), String> {
    let script = "if(performance.now()!==0)throw Error('the page starts at 0, not '+performance.now());\
        if(Math.abs(Date.now()-performance.timeOrigin)>1)throw Error('timeOrigin');\
        const step=time=>{if(time!==performance.now())throw Error(time+' is not '+performance.now());box.style.width=time/10+'px';requestAnimationFrame(step)};\
        requestAnimationFrame(step)";
    let mut session = page("", script)?;
    near(&mut session, 1.6)?;
    session.advance(984)?;
    // The last frame by one second: 62 frames of 16 ms.
    near(&mut session, 99.2)?;
    let (found, _) = width(&mut session)?;
    assert!((found - 99.2).abs() < 0.1, "{found}");
    Ok(())
}

#[test]
fn a_page_is_drawn_and_pressed_beyond_its_viewport() -> Result<(), String> {
    let mut session = page(
        "#stage{height:3000px;position:relative}#box{position:absolute;top:2990px;width:100%}",
        "box.onclick=()=>box.style.background='#00ff00'",
    )?;
    let pixel = |session: &mut Session, scale: f64| -> Result<([u8; 4], u32, u32), String> {
        let frame = session.area_frame([0, 2980, 320, 20], scale)?;
        let at = ((15.0 * scale) as usize * frame.width as usize + 5) * 4;
        let found = frame.rgba.get(at..at + 4).and_then(|pixel| pixel.try_into().ok()).ok_or("a pixel")?;
        Ok((found, frame.width, frame.height))
    };
    assert_eq!(pixel(&mut session, 1.0)?, ([86, 69, 212, 255], 320, 20));
    assert_eq!(pixel(&mut session, 2.0)?, ([86, 69, 212, 255], 640, 40));
    assert_eq!(session.element_at(5.0, 2995.0)?.map(|element| element.tag), Some("div".to_owned()));
    assert!(session.click(5.0, 2995.0)?);
    assert_eq!(pixel(&mut session, 1.0)?.0, [0, 255, 0, 255]);
    assert!(session.area_frame([0, 0, 320, 0], 1.0).is_err() && session.area_frame([0, 0, 320, 3000], 8.0).is_err());
    Ok(())
}
