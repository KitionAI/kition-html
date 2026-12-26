//! Replay a page on a private script clock. Never advance the editor's preview, nor restart it: the
//! files a movie needs and the preview was not given are kept apart ([`HtmlDocument::set_movie_file`]).
use std::io::Cursor;

use kition_html_engine::{PAGE_LIMIT, SessionHandle};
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
/// The most pixels all the pictures of one movie may have.
const MAX_MOVIE_PIXELS: u64 = 600_000_000;

/// How far the page is run at once to learn which files it asks for, in milliseconds.
const FILES_STEP: u64 = 100;

/// The frames per second of a movie and how many frames its length makes.
fn timing(options: &Value) -> Result<(u64, u64), String> {
    let duration = integer(options, "duration", 3000, 1, 60_000)?;
    let fps = integer(options, "fps", 24, 1, 60)?;
    Ok((fps, (duration * fps).div_ceil(1000)))
}

/// When frame `index` is shown, in milliseconds: each rounded on its own, so no drift adds up.
fn shown_at(index: u64, fps: u64) -> u64 {
    (index * 1000 + fps / 2) / fps
}

impl HtmlDocument {
    /// The page from its start, with the files of the preview and those handed over for a movie.
    fn movie_session(&self) -> Result<SessionHandle, String> {
        let mut resources = self.movie_files.clone();
        resources.extend(self.resources.clone());
        SessionHandle::new(self.source().to_owned(), resources, self.options.clone())
    }

    /// The files a movie with these `options` (its `duration` and `fps`) asks for and has not, each
    /// once: one of the page's folder by its path under [`PAGE_FOLDER`], percent-encoded as the page
    /// writes it, an asset by its reference (`kition-asset:<sha256>`), any other by its address.
    pub fn movie_missing(&self, options: &Value) -> Result<Vec<String>, String> {
        let (fps, count) = timing(options)?;
        let session = self.movie_session()?;
        let (end, mut at) = (shown_at(count - 1, fps), 0);
        while at < end {
            let step = FILES_STEP.min(end - at);
            session.advance(step)?;
            at += step;
        }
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
        Ok(())
    }

    /// The files handed over for a movie are let go: the next movie asks for them again.
    pub fn forget_movie_files(&mut self) {
        self.movie_files.clear();
    }

    /// The size of a movie of the page, in CSS pixels: the page as it opens to the end of its
    /// content, at most what a picture of it shows ([`PAGE_LIMIT`]) and a movie holds, or the
    /// viewport alone once a host set one.
    fn movie_size(&self, session: &SessionHandle) -> Result<(u32, u32), String> {
        let viewport = (self.options.width, self.options.height);
        if !self.whole_page {
            return Ok(viewport);
        }
        let (width, height) = session.page_size()?;
        let width = width.min(PAGE_LIMIT.0.max(viewport.0));
        let tallest = PAGE_LIMIT.1.min(MAX_PICTURE.0 / width.next_multiple_of(2)).min(MAX_PICTURE.1) / 2 * 2;
        Ok((width, height.min(tallest.max(viewport.1))))
    }

    /// Export an animation starting at page load. Duration is in milliseconds.
    pub fn render_mp4(&self, options: &Value) -> Result<Vec<u8>, String> {
        if !options.is_object() && !options.is_null() {
            return Err("movie options must be an object".into());
        }
        if let Some(key) = options.as_object().and_then(|o| o.keys().find(|key| !matches!(key.as_str(), "duration" | "fps"))) {
            return Err(format!("unknown movie option: {key}"));
        }
        let (fps, count) = timing(options)?;
        let session = self.movie_session()?;
        let (w, h) = self.movie_size(&session)?;
        let size = [w.next_multiple_of(2), h.next_multiple_of(2)];
        let pixels = u64::from(size[0]) * u64::from(size[1]);
        if pixels > u64::from(MAX_PICTURE.0) || size[0] > MAX_PICTURE.1 || size[1] > MAX_PICTURE.1 {
            return Err(format!("reduce the viewport for MP4: a picture of {} x {} pixels is too large for a movie", size[0], size[1]));
        }
        if pixels * count > MAX_MOVIE_PIXELS {
            let most = MAX_MOVIE_PIXELS / pixels;
            return Err(format!(
                "reduce the duration or frame rate for MP4: at {} x {} pixels a movie has at most {most} pictures, not {count}",
                size[0], size[1]
            ));
        }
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
        let mut padded = if size == [w, h] { Vec::new() } else { vec![0; pixels as usize * 4] };
        for index in 0..count {
            let now = shown_at(index, fps);
            if index > 0 {
                session.advance(now - previous)?;
            }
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
