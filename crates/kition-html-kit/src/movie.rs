//! Replay a page on a private script clock. Never advance the editor's preview, nor restart it: the
//! files a movie needs and the preview was not given are kept apart ([`HtmlDocument::set_movie_file`]).
use std::collections::BTreeSet;
use std::io::Cursor;

use kition_html_engine::{PAGE_LIMIT, SessionHandle, lent};
use kition_media_assembly::{MovieWriter, RawFrames};
use serde_json::Value;

use crate::{HtmlDocument, PAGE_FOLDER, asset};

fn integer(params: &Value, key: &str, default: u64, min: u64, max: u64) -> Result<u64, String> {
    match params.get(key) {
        None => Ok(default),
        Some(v) => v.as_u64().filter(|n| (min..=max).contains(n)).ok_or_else(|| format!("{key} must be an integer from {min} to {max}")),
    }
}

/// The largest picture a movie is made of: its pixels and its longest side.
const MAX_PICTURE: (u32, u32) = (4_194_304, 4096);
/// The most pixels all the pictures of one movie may have. A movie is drawn and encoded in one call
/// that answers when all of it is done: nothing can stop it or ask how far it is, and in the editor
/// nothing else is drawn meanwhile. This bounds how long that takes, whatever the size of the page;
/// a page of one viewport (640 x 480) has its longest movie, a minute, at 30 frames a second in it.
const MAX_MOVIE_PIXELS: u64 = 600_000_000;
/// The longest movie, in milliseconds.
const MAX_DURATION: u64 = 60_000;

/// The pictures a movie may have when each has `size` pixels; refuses a size no movie has.
fn most_pictures(size: [u32; 2]) -> Result<u64, String> {
    let pixels = u64::from(size[0]) * u64::from(size[1]);
    if pixels > u64::from(MAX_PICTURE.0) || size[0] > MAX_PICTURE.1 || size[1] > MAX_PICTURE.1 {
        return Err(format!("reduce the viewport for MP4: a picture of {} x {} pixels is too large for a movie", size[0], size[1]));
    }
    Ok(MAX_MOVIE_PIXELS / pixels.max(1))
}

/// How many pictures a movie of `duration` milliseconds has at `fps`; refuses more than it may have
/// ([`most_pictures`]), saying the longest that fits.
fn pictures(size: [u32; 2], duration: u64, fps: u64) -> Result<u64, String> {
    let (count, most) = (frames(duration, fps), most_pictures(size)?);
    if count > most {
        return Err(format!(
            "reduce the duration or frame rate for MP4: at {} x {} pixels a movie has at most {most} pictures, not {count}: at most {} ms at {fps} fps",
            size[0],
            size[1],
            most * 1000 / fps
        ));
    }
    Ok(count)
}

/// Bound the gap between clock steps during both discovery and export. Even a 1 ms
/// interval fits inside the per-step timer budget when pictures are far apart.
const REPLAY_STEP: u64 = 100;

/// The duration of a movie, in milliseconds, and its frames per second.
fn timing(options: &Value) -> Result<(u64, u64), String> {
    Ok((integer(options, "duration", 3000, 1, MAX_DURATION)?, integer(options, "fps", 24, 1, 60)?))
}

/// How many frames `duration` milliseconds have at `fps`.
fn frames(duration: u64, fps: u64) -> u64 {
    (duration * fps).div_ceil(1000)
}

/// When frame `index` is shown, in milliseconds: each rounded on its own, so no drift adds up.
fn shown_at(index: u64, fps: u64) -> u64 {
    (index * 1000 + fps / 2) / fps
}

/// The page may fail at load or between two pictures.
/// Only the final replay is authoritative. File and font discovery can still supply missing inputs.
fn check_scripts(session: &SessionHandle, now: u64) -> Result<(), String> {
    if let Some((at, reason)) = session.first_script_failure()? {
        let millis = at.as_nanos() as f64 / 1_000_000.0;
        return Err(format!("Cannot export MP4 at {now} ms: JavaScript failed at page time {millis} ms in {reason}"));
    }
    Ok(())
}

/// Run up to the next picture, reporting failures against that picture even if
/// its interval needs several bounded steps.
fn advance_to_picture(session: &SessionHandle, mut previous: u64, now: u64) -> Result<(), String> {
    while previous < now {
        let step = REPLAY_STEP.min(now - previous);
        session.advance(step)?;
        check_scripts(session, now)?;
        previous += step;
    }
    Ok(())
}

impl HtmlDocument {
    /// The page from its start, with the files of the preview and those handed over for a movie.
    fn movie_session(&self) -> Result<SessionHandle, String> {
        let mut resources = self.movie_files.clone();
        resources.extend(self.resources.clone());
        SessionHandle::at_load(self.source().to_owned(), resources, self.options.clone())
    }

    /// The page run from its start through a movie with these `options`, and `look`ed at as it opens and
    /// each time it changed.
    fn run_through(&self, options: &Value, mut look: impl FnMut(&SessionHandle) -> Result<(), String>) -> Result<SessionHandle, String> {
        let (duration, fps) = timing(options)?;
        let session = self.movie_session()?;
        look(&session)?;
        let (end, mut at) = (shown_at(frames(duration, fps) - 1, fps), 0);
        while at < end {
            let step = REPLAY_STEP.min(end - at);
            if session.advance(step)? {
                look(&session)?;
            }
            at += step;
        }
        Ok(session)
    }

    /// The fonts of the computer a movie with these `options` is drawn with, those of text it shows
    /// only later among them.
    pub(crate) fn movie_fonts(&self, options: &Value) -> Result<BTreeSet<lent::Use>, String> {
        let mut fonts = BTreeSet::new();
        self.run_through(options, |session| {
            fonts.extend(lent::wanted_at_once(&session.page_text()?));
            Ok(())
        })?;
        Ok(fonts)
    }

    /// The files a movie with these `options` (its `duration` and `fps`) asks for and has not, each
    /// once: one of the page's folder by its path under [`PAGE_FOLDER`], percent-encoded as the page
    /// writes it, an asset by its reference (`kition-asset:<sha256>`), any other by its address.
    pub fn movie_missing(&self, options: &Value) -> Result<Vec<String>, String> {
        let session = self.run_through(options, |_| Ok(()))?;
        let mut files: Vec<String> = session
            .missing_files()?
            .into_iter()
            .map(|url| match url.strip_prefix("https://kit.invalid").map(|path| path.split(['?', '#']).next().unwrap_or(path)) {
                Some(path) if path.len() > PAGE_FOLDER.len() && path.starts_with(PAGE_FOLDER) => path.to_owned(),
                _ => url,
            })
            .collect();
        files.sort();
        files.dedup();
        Ok(files)
    }

    /// Hands a movie the file `name` it asked for ([`movie_missing`](Self::movie_missing)). The
    /// preview goes on as it is, without it.
    pub fn set_movie_file(&mut self, name: String, bytes: Vec<u8>) -> Result<(), String> {
        let name = match asset::asset_hash_of(&name) {
            Some(hash) if asset::sha256_hex(&bytes) == hash => asset::asset_ref(hash),
            Some(_) => return Err(format!("invalid-params: the bytes do not hash to `{name}`")),
            None => {
                Self::check_resource_path(&name)?;
                name
            }
        };
        self.check_resource_size(&name, bytes.len())?;
        self.movie_files.insert(name, bytes);
        self.movie_opens.set(None);
        Ok(())
    }

    /// The files handed over for a movie are let go: the next movie asks for them again.
    pub fn forget_movie_files(&mut self) {
        if !self.movie_files.is_empty() {
            self.movie_files.clear();
            self.movie_opens.set(None);
        }
    }

    /// The size of a movie of the page, in CSS pixels, from the page's own as it opened: to the end
    /// of its content, at most what a picture of it shows ([`PAGE_LIMIT`]) and a movie holds, or
    /// the viewport alone once a host set one.
    fn movie_size(&self, (width, height): (u32, u32)) -> (u32, u32) {
        let viewport = (self.options.width, self.options.height);
        if !self.whole_page {
            return viewport;
        }
        let width = width.min(PAGE_LIMIT.0.max(viewport.0));
        let tallest = PAGE_LIMIT.1.min(MAX_PICTURE.0 / width.next_multiple_of(2)).min(MAX_PICTURE.1) / 2 * 2;
        (width, height.min(tallest.max(viewport.1)))
    }

    /// Measure at time zero. Even a fresh preview may have changed size in its first 16 ms: by a timer,
    /// or by the second animation callback.
    fn movie_opens_at(&self) -> Result<(u32, u32), String> {
        self.follow_fonts();
        if let Some(size) = self.movie_opens.get() {
            return Ok(size);
        }
        let size = self.movie_session()?.page_size()?;
        self.movie_opens.set(Some(size));
        Ok(size)
    }

    /// How many pictures a movie of the page may have: its duration times its frame rate, so the
    /// editor offers only what the export takes. The page counts as large as the movie opens it, with
    /// the files handed over for it ([`set_movie_file`](Self::set_movie_file)) and the fonts that came.
    pub fn movie_pictures(&self) -> Result<u32, String> {
        let (w, h) = self.movie_size(self.movie_opens_at()?);
        Ok(most_pictures([w.next_multiple_of(2), h.next_multiple_of(2)])? as u32)
    }

    /// Export an animation starting at page load. Duration is in milliseconds.
    pub fn render_mp4(&self, options: &Value) -> Result<Vec<u8>, String> {
        if !options.is_object() && !options.is_null() {
            return Err("movie options must be an object".into());
        }
        if let Some(key) = options.as_object().and_then(|o| o.keys().find(|key| !matches!(key.as_str(), "duration" | "fps"))) {
            return Err(format!("unknown movie option: {key}"));
        }
        let (duration, fps) = timing(options)?;
        let session = self.movie_session()?;
        check_scripts(&session, 0)?;
        let (w, h) = self.movie_size(session.page_size()?);
        let size = [w.next_multiple_of(2), h.next_multiple_of(2)];
        let count = pictures(size, duration, fps)?;
        let spec = RawFrames { size, fps: fps as u32, count: count as u32, rgba: true, quality: 18 };
        let mut output = Cursor::new(Vec::new());
        let mut track = kition_media_assembly::Soundtrack::new(spec.count, spec.fps, options).map_err(|e| e.to_string())?;
        if track.source_audio() {
            for recording in session.recordings()? {
                let bytes = std::sync::Arc::new(recording.bytes);
                if recording.video && kition_media_playback::probe(&bytes).map_err(|e| e.to_string())?.audio.is_none() {
                    continue;
                }
                track.add(&recording.name, bytes.as_slice().into(), Default::default(), recording.repeat).map_err(|e| e.to_string())?;
            }
        }
        let sound = track.finish().map_err(|e| e.to_string())?;
        let mut writer = MovieWriter::new(&mut output, &spec, sound).map_err(|e| e.to_string())?;
        let mut previous = 0;
        let mut padded = if size == [w, h] { Vec::new() } else { vec![0; size[0] as usize * size[1] as usize * 4] };
        for index in 0..count {
            let now = shown_at(index, fps);
            advance_to_picture(&session, previous, now)?;
            previous = now;
            let frame =
                if (w, h) == (self.options.width, self.options.height) { session.frame(1.)? } else { session.area_frame([0, 0, w, h], 1.)? };
            if (frame.width, frame.height) != (w, h) || frame.rgba.len() != w as usize * h as usize * 4 {
                return Err("unexpected movie frame size".into());
            }
            let bytes = if padded.is_empty() {
                &frame.rgba
            } else {
                for (src, dst) in frame.rgba.chunks_exact(w as usize * 4).zip(padded.chunks_exact_mut(size[0] as usize * 4)) {
                    dst[..src.len()].copy_from_slice(src);
                }
                &padded
            };
            writer.push(bytes).map_err(|e| e.to_string())?;
        }
        writer.finish().map_err(|e| e.to_string())?;
        Ok(output.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use kition_kit::KitDocument;

    use super::*;

    #[test]
    fn movie_script_samples_the_same_animation_at_different_rates() -> Result<(), String> {
        // The red channel counts completed callbacks, at 0 ms and every 16 ms. Check the pixels before encoding.
        let html = br#"<style>body{margin:0;background:black}</style><body><script>
          let n = 0
          function frame() {
            document.body.style.background = 'rgb(' + (++n) + ',0,0)'
            requestAnimationFrame(frame)
          }
          requestAnimationFrame(frame)
        </script>"#;
        let mut page = HtmlDocument::open("Clock.html", html)?;
        page.set_viewport(32, 32, false)?;
        for fps in [2, 24, 30, 60] {
            let session = page.movie_session()?;
            let mut previous = 0;
            for index in 0..=fps {
                let now = shown_at(index, fps);
                advance_to_picture(&session, previous, now)?;
                previous = now;
                if matches!(now, 0 | 500 | 1000) {
                    let frame = session.frame(1.)?;
                    assert!(frame.diagnostics.is_empty(), "{:?}", frame.diagnostics);
                    assert_eq!(frame.rgba.first(), Some(&((now / 16 + 1) as u8)), "{fps} fps at {now} ms");
                }
            }
        }
        Ok(())
    }

    #[test]
    fn movie_script_runs_timers_of_no_delay_before_the_first_frame() -> Result<(), String> {
        for script in [
            // The timer makes what the callback requested before it draws.
            "let color; requestAnimationFrame(() => document.body.style.background = color.name); setTimeout(() => color = { name: 'lime' }, 0)",
            "setTimeout(() => requestAnimationFrame(() => document.body.style.background = 'lime'), 0)",
        ] {
            let html = format!("<style>body{{margin:0;background:black}}</style><body><script>{script}</script>");
            let mut page = HtmlDocument::open("Order.html", html.as_bytes())?;
            page.set_viewport(32, 32, false)?;
            let session = page.movie_session()?;
            advance_to_picture(&session, 0, 0)?;
            let frame = session.frame(1.)?;
            assert!(frame.diagnostics.is_empty(), "{script}: {:?}", frame.diagnostics);
            assert_eq!(frame.rgba.get(..3), Some(&[0, 255, 0][..]), "{script}");
        }
        Ok(())
    }

    #[test]
    fn the_longest_movie_said_is_one_the_export_takes() {
        for size in [[640, 480], [640, 700], [640, 2880], [1920, 2184], [1456, 2880]] {
            let most = most_pictures(size).unwrap_or(0);
            assert!(most > 0, "{size:?}");
            for fps in [1, 24, 25, 30, 60] {
                let longest = most * 1000 / fps;
                assert_eq!(pictures(size, longest, fps).map(|count| count <= most), Ok(true), "{size:?} at {fps}");
                let refused = pictures(size, longest + 1, fps).err().unwrap_or_default();
                assert!(refused.contains(&format!("at most {longest} ms at {fps} fps")), "{size:?}: {refused}");
            }
        }
        // The page of one viewport has the whole minute at 30 frames a second.
        assert_eq!(pictures([640, 480], MAX_DURATION, 30), Ok(1800));
        assert_eq!(most_pictures([640, 2880]), Ok(325));
        assert!(most_pictures([4098, 2]).is_err() && most_pictures([2050, 2048]).is_err());
    }

    #[test]
    fn a_movie_is_as_large_as_the_page_opened() -> Result<(), String> {
        let grows = b"<!doctype html><style>body{margin:0}div{height:700px}</style><div></div><script>setTimeout(()=>document.querySelector('div').style.height='2880px',400)</script>";
        let mut page = HtmlDocument::open("Grows.html", grows)?;
        assert_eq!(page.movie_pictures()?, 1339);
        page.execute("preview.advance", serde_json::json!({ "duration": 500 }))?;
        assert_eq!((page.height(), page.movie_pictures()?), (2880, 1339), "a script made the preview longer, not the movie");
        page.execute(
            "file.setSource",
            serde_json::json!({ "source": "<!doctype html><style>body{margin:0}</style><div style='height:9000px'></div>" }),
        )?;
        assert_eq!(page.movie_pictures()?, 325, "an edit made the page longer");
        let refused = page.render_mp4(&serde_json::json!({ "duration": 13_542, "fps": 24 })).err().unwrap_or_default();
        assert!(refused.contains("at most 13541 ms at 24 fps"), "{refused}");
        // A host that shows its own viewport has a movie of that.
        page.set_viewport(320, 240, false)?;
        assert_eq!(page.movie_pictures()?, 7812);
        Ok(())
    }
}
