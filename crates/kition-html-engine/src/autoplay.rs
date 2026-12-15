//! Resolve the page's automatic media through the same resource map as images.
//! A document never opens a file or makes a network request for a recording.
use crate::{ASSET_SCHEME, Session, asset_bytes};
use blitz_dom::Document;
use url::Url;

pub struct Recording {
    pub name: String,
    pub bytes: Vec<u8>,
    pub repeat: bool,
    pub video: bool,
}

struct Source {
    url: Url,
    repeat: bool,
    video: bool,
}

impl Session {
    fn media_sources(&self) -> Result<Vec<Source>, String> {
        let dom = self.document.inner();
        let ids = dom.query_selector_all("audio[autoplay],video[autoplay]").map_err(|_| "media query failed")?;
        let mut sources = Vec::new();
        for id in ids {
            let Some(node) = dom.get_node(id) else { continue };
            let Some(element) = node.element_data() else { continue };
            let has = |key: &str| element.attrs.iter().any(|attr| &*attr.name.local == key);
            if has("muted") {
                continue;
            }
            let src = element.attrs.iter().find(|a| &*a.name.local == "src").or_else(|| {
                node.children.iter().find_map(|&child| {
                    let data = dom.get_node(child)?.element_data()?;
                    if &*data.name.local != "source" {
                        return None;
                    }
                    data.attrs.iter().find(|a| &*a.name.local == "src")
                })
            });
            let Some(src) = src else { continue };
            if sources.len() >= 128 {
                return Err("expected at most 128 automatic recordings".into());
            }
            let url = dom.base_url().join(src.value.trim()).map_err(|_| "invalid recording address")?;
            sources.push(Source { url, repeat: has("loop"), video: &*element.name.local == "video" });
        }
        Ok(sources)
    }

    pub(crate) fn missing_media(&self) -> Vec<String> {
        self.media_sources()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|source| {
                let url = source.url;
                let key = match url.scheme() {
                    "data" => return None,
                    ASSET_SCHEME => crate::asset_key(&url)?,
                    "https" if url.host_str() == Some("kit.invalid") => url.path(),
                    _ => return None,
                };
                (!self.provider.resources.contains_key(key)).then(|| format!("resource-unavailable: {url}"))
            })
            .collect()
    }

    pub(crate) fn recordings(&self) -> Result<Vec<Recording>, String> {
        let mut remaining = 64usize << 20;
        let mut result = Vec::new();
        for source in self.media_sources()? {
            let url = source.url;
            let mut name = url.path().to_owned();
            let data = match url.scheme() {
                "data" => {
                    let value = data_url::DataUrl::process(url.as_str()).map_err(|_| "invalid recording data URL")?;
                    name = match value.mime_type().subtype.as_str() {
                        "mpeg" | "mp3" => "sound.mp3",
                        "flac" | "x-flac" => "sound.flac",
                        "aiff" | "x-aiff" => "sound.aiff",
                        _ => "sound",
                    }
                    .into();
                    value.decode_to_vec().ok().map(|(bytes, _)| bytes)
                }
                "https" if url.host_str() == Some("kit.invalid") => self.provider.resources.get(url.path()).cloned(),
                ASSET_SCHEME => asset_bytes(&self.provider.resources, &url),
                _ => None,
            };
            let bytes = data.ok_or("an autoplay recording is unavailable, supply a local resource or embed a data URL")?;
            remaining = remaining.checked_sub(bytes.len()).ok_or("automatic recordings exceed 64 MiB")?;
            result.push(Recording { name, bytes, repeat: source.repeat, video: source.video });
        }
        Ok(result)
    }
}
