//! `html_export` of a movie longer than one message of the Kit Process Protocol (64 MiB, 48 MB of a
//! file in base64), through the kits' MCP server's tools and the `kition-html` executable: the answer
//! comes in parts (the feature `answer.parts`), and the file is a whole movie. The host skipped such an
//! answer, and the export never ended (case `regressions/issue-large-movie-in-one-message`).
#![allow(clippy::unwrap_used, clippy::panic)]

use std::path::PathBuf;
use std::time::Duration;

use kition_kits::control::Limits;
use kition_kits::tools::{self, CallOptions};
use kition_kits::{KitDefinition, KitManager};
use serde_json::json;

const MANIFEST: &str = include_str!("../../../kit.json");
/// In base64 this is more than a message holds.
const MORE_THAN_A_MESSAGE: usize = 48 << 20;

/// A picture of `side` x `side` points in black, white and the six colours between, in no order: what a
/// movie holds least well.
fn noise(side: u32) -> Vec<u8> {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let points = (0..side * side).flat_map(|_| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        [0, 1, 2].map(|bit| if state >> (40 + bit) & 1 == 1 { 255 } else { 0 })
    });
    let data: Vec<u8> = points.collect();
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, side, side);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(&data).unwrap();
    png
}

/// A page of noise that jumps with every picture of the movie.
fn page() -> String {
    let picture = kition_kit_server::protocol::base64::encode(&noise(256));
    format!(
        "<!doctype html><title>Noise</title><style>body{{margin:0}}div{{width:1920px;height:2180px;background:url(data:image/png;base64,{picture})}}</style>\
         <div></div><script>let n=0;setInterval(()=>{{n++;document.querySelector('div').style.backgroundPosition=(n*89%256)+'px '+(n*151%256)+'px'}},40)</script>"
    )
}

/// The names of the boxes an MP4 file consists of; `None` when the last one does not end with the file.
fn boxes(movie: &[u8]) -> Option<Vec<String>> {
    let (mut at, mut names) = (0, Vec::new());
    while at < movie.len() {
        let size = u32::from_be_bytes(movie.get(at..at + 4)?.try_into().ok()?);
        names.push(String::from_utf8_lossy(movie.get(at + 4..at + 8)?).into_owned());
        at += usize::try_from(size).ok().filter(|size| *size >= 8)?;
    }
    (at == movie.len()).then_some(names)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_movie_larger_than_a_message_arrives_whole() {
    let kit = KitDefinition::from_manifest_text(MANIFEST).unwrap();
    let dir = std::env::temp_dir().join(format!("kition-html-large-movie-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::fs::canonicalize(dir).unwrap();
    std::fs::write(dir.join("Noise.html"), page()).unwrap();
    let program = PathBuf::from(env!("CARGO_BIN_EXE_kition-html"));
    // How long a build without optimization takes to make the movie is not what is asked here.
    let limits = Limits { call_timeout: Duration::from_secs(900), ..Limits::default() };
    let kits = KitManager::new(Some(dir.clone()), vec![(kit, Some(program))]).with_limits(limits).unwrap();

    let input = json!({ "path": "Noise.html", "to": "Noise.mp4", "options": { "duration": 440, "fps": 25 } });
    let answer = match tools::call_as(&kits, "html_export", &input, CallOptions::default(), "agent-me").await {
        Some(Ok(output)) => output.output,
        Some(Err(error)) => panic!("html_export: {}", error.structured()),
        None => panic!("html_export is no tool"),
    };
    let movie = std::fs::read(dir.join("Noise.mp4")).unwrap();
    assert!(movie.len() > MORE_THAN_A_MESSAGE, "{} bytes are one message", movie.len());
    assert_eq!(answer["bytes"], json!(movie.len()), "{answer}");
    let boxes = boxes(&movie).unwrap();
    for name in ["ftyp", "moov", "mdat"] {
        assert!(boxes.iter().any(|found| found == name), "{name} is in {boxes:?}");
    }

    kits.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
