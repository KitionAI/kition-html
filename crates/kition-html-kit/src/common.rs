//! The commands every kit answers (KitCommon 1.0, section 3) that a page has: `file.inspect` (the
//! whole file), `file.render` (a picture of the page for an agent), `file.properties` (the file's
//! facts; a page has no metadata to change), and `edit.find` and `edit.replace` over the page's
//! HTML source. Find answers `{ count, current }` (section 3.1) and, for the match it shows, where it
//! is in the source: `start` and `end` in Unicode scalar values (characters).
use base64::Engine as _;
use kition_html_engine::Rendered;
use kition_kit::raster;
use serde_json::{Value, json};

/// What a find looks for: the text and how it matches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Query {
    pub text: String,
    pub match_case: bool,
    pub whole_word: bool,
}

impl Query {
    /// The query of an `edit.find` or `edit.replace` call.
    pub fn of(command: &str, params: &Value) -> Result<Self, String> {
        let text = params.get("text").and_then(Value::as_str).ok_or_else(|| format!("{command}: `text` must be a string"))?;
        if text.is_empty() {
            return Err(format!("{command}: `text` must not be empty"));
        }
        Ok(Self { text: text.to_owned(), match_case: flag(command, params, "matchCase")?, whole_word: flag(command, params, "wholeWord")? })
    }
}

/// A boolean parameter, `false` when absent.
pub(crate) fn flag(command: &str, params: &Value, name: &str) -> Result<bool, String> {
    match params.get(name) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(value)) => Ok(*value),
        Some(other) => Err(format!("{command}: `{name}` is {other}: true or false")),
    }
}

/// Where the last find stood: its query and the byte offset of the match it showed (or of the
/// place it searched from, when it found none). The next find with the same query goes on after it;
/// a new query searches from there, so typing a longer query keeps the match it is on.
#[derive(Clone, Debug, Default)]
pub(crate) struct FindState {
    pub query: Option<Query>,
    pub from: usize,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn same_char(a: char, b: char, match_case: bool) -> bool {
    a == b || (!match_case && a.to_lowercase().eq(b.to_lowercase()))
}

/// The matches of `query` in `source`, in order and not overlapping, as byte ranges.
pub(crate) fn matches(source: &str, query: &Query) -> Vec<(usize, usize)> {
    let needle: Vec<char> = query.text.chars().collect();
    let mut found = Vec::new();
    let mut next = 0;
    for (start, _) in source.char_indices() {
        if start < next {
            continue;
        }
        let mut rest = source[start..].char_indices();
        let mut end = start;
        let mut whole = true;
        for wanted in &needle {
            match rest.next() {
                Some((offset, c)) if same_char(c, *wanted, query.match_case) => end = start + offset + c.len_utf8(),
                _ => {
                    whole = false;
                    break;
                }
            }
        }
        if !whole {
            continue;
        }
        if query.whole_word
            && ((source[..start].chars().next_back().is_some_and(is_word) && needle.first().copied().is_some_and(is_word))
                || (source[end..].chars().next().is_some_and(is_word) && needle.last().copied().is_some_and(is_word)))
        {
            continue;
        }
        found.push((start, end));
        next = end;
    }
    found
}

/// The match a find shows: after `from` when it goes on with the same query (`again`), at or after
/// `from` for a new one, before it going backward; past the end it wraps around.
pub(crate) fn choose(found: &[(usize, usize)], from: usize, again: bool, backward: bool) -> Option<usize> {
    if found.is_empty() {
        return None;
    }
    if backward {
        return found.iter().rposition(|(start, _)| *start < from).or(Some(found.len() - 1));
    }
    found.iter().position(|(start, _)| if again { *start > from } else { *start >= from }).or(Some(0))
}

/// `{ count, current }` (current from 1, 0 for none) and the shown match's `start` and `end` in
/// Unicode scalar values.
pub(crate) fn answer(source: &str, found: &[(usize, usize)], shown: Option<usize>) -> Value {
    let mut answer = json!({ "count": found.len(), "current": shown.map_or(0, |index| index + 1) });
    if let (Some(index), Some(object)) = (shown, answer.as_object_mut()) {
        let (start, end) = found[index];
        let units = |byte: usize| source[..byte].chars().count();
        object.insert("start".into(), json!(units(start)));
        object.insert("end".into(), json!(units(end)));
    }
    answer
}

/// The page's title as its source writes it (the text of its first `<title>`), or `None`.
pub(crate) fn title(source: &str) -> Option<String> {
    // ASCII lower case keeps every byte where it is, so offsets in it are offsets in `source`.
    let lower = source.to_ascii_lowercase();
    let open = lower.find("<title")?;
    let content = open + lower[open..].find('>')? + 1;
    let close = content + lower[content..].find("</title")?;
    let text = source[content..close].split_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty()).then_some(text)
}

/// `file.inspect`: the whole file, which is its source, with its title (left out when the page
/// has none) and size.
pub(crate) fn inspect(source: &str) -> Value {
    let mut inspected = json!({
        "bytes": source.len(),
        "characters": source.chars().count(),
        "lines": lines(source),
        "source": source,
    });
    if let (Some(title), Some(fields)) = (title(source), inspected.as_object_mut()) {
        fields.insert("title".into(), json!(title));
    }
    inspected
}

pub(crate) fn lines(source: &str) -> usize {
    if source.is_empty() { 0 } else { source.lines().count() }
}

/// `file.properties`: the page's facts as `{ label, value }` rows; a page has no metadata a person
/// changes apart from its source.
pub(crate) fn properties(source: &str) -> Value {
    let fact = |label: &str, value: String| json!({ "label": label, "value": value });
    let mut facts = Vec::new();
    if let Some(title) = title(source) {
        facts.push(fact("Title", title));
    }
    facts.push(fact("Bytes", source.len().to_string()));
    facts.push(fact("Characters", source.chars().count().to_string()));
    facts.push(fact("Lines", lines(source).to_string()));
    json!({ "facts": facts, "metadata": {} })
}

/// The largest scale `file.render` draws at, in device pixels per CSS pixel.
pub(crate) const MAX_RENDER_SCALE: f64 = 2.0;
/// The range of `maxSize`, the longer side in pixels.
pub(crate) const MAX_SIZE: std::ops::RangeInclusive<u64> = 16..=4096;

/// The CSS selector of `file.render`'s `target: { path }`, or `None` for the page.
pub(crate) fn render_target(params: &Value) -> Result<Option<&str>, String> {
    match params.get("target").filter(|target| !target.is_null()) {
        None => Ok(None),
        Some(target) => match target.get("path").and_then(Value::as_str).filter(|path| !path.trim().is_empty()) {
            Some(path) => Ok(Some(path)),
            None => Err(format!("invalid-params: file.render: `target` is {target}: {{ path }}, the CSS selector of an element")),
        },
    }
}

/// The scale `file.render` draws the `width` × `height` page at: `scale` (1 when absent, at most
/// [`MAX_RENDER_SCALE`]), smaller when `maxSize` asks for it.
pub(crate) fn render_scale(params: &Value, width: u32, height: u32) -> Result<f64, String> {
    let mut scale = match params.get("scale") {
        None | Some(Value::Null) => 1.0,
        Some(value) => value
            .as_f64()
            .filter(|scale| scale.is_finite() && *scale > 0.0 && *scale <= MAX_RENDER_SCALE)
            .ok_or_else(|| format!("file.render: `scale` is {value}: pixels per CSS pixel, more than 0 and at most {MAX_RENDER_SCALE}"))?,
    };
    if let Some(value) = params.get("maxSize").filter(|value| !value.is_null()) {
        let max = value
            .as_u64()
            .filter(|max| MAX_SIZE.contains(max))
            .ok_or_else(|| format!("file.render: `maxSize` is {value}: the longer side in pixels, {} to {}", MAX_SIZE.start(), MAX_SIZE.end()))?;
        scale = scale.min(max as f64 / f64::from(width.max(height).max(1)));
    }
    Ok(scale)
}

/// The `file.render` answer for a picture: `{ png, mimeType, pixelWidth, pixelHeight, scale }`.
pub(crate) fn picture(frame: &Rendered, scale: f64) -> Result<Value, String> {
    Ok(json!({
        "png": base64::engine::general_purpose::STANDARD.encode(frame.png()?),
        "mimeType": "image/png",
        "pixelWidth": frame.width,
        "pixelHeight": frame.height,
        "scale": scale,
    }))
}

/// `frame` (drawn at scale 1) made smaller by `scale` (below 1).
pub(crate) fn smaller(frame: &Rendered, scale: f64) -> Rendered {
    let side = |extent: u32| ((f64::from(extent) * scale).round() as u32).max(1);
    let (width, height) = (side(frame.width), side(frame.height));
    let rgba = raster::render(raster::Frame { rgba: &frame.rgba, width: frame.width, height: frame.height }, 0.0, 0.0, scale, width, height);
    Rendered { width, height, rgba, diagnostics: Vec::new(), geometry: Vec::new() }
}
