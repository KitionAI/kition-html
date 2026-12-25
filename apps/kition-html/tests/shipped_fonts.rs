//! Regression: the executable drew Chinese, Japanese and Korean as boxes, so an agent's preview had
//! none of such text. It draws with the faces of the editor, files the kit's lock lists, read beside the
//! executable or in the machine's folder for all kits; the executable holds none of them.
use std::{
    fs,
    io::Write,
    process::{Command, Stdio},
};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

/// The pixels the executable draws for `text` in a row of 80 x 40 pixels.
fn drawn(name: &str, text: &str) -> Result<Vec<u8>> {
    let picture = std::env::temp_dir().join(format!("kition-html-fonts-{}-{name}.png", std::process::id()));
    let output = picture.to_str().ok_or("non-UTF-8 temporary directory")?;
    let mut child = Command::new(env!("CARGO_BIN_EXE_kition-html"))
        .args(["render", "-", "--width", "80", "--height", "40", "--output", output])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let page = format!("<!doctype html><meta charset=utf-8><style>body{{margin:4px;font:24px/32px Inter}}</style>{text}");
    child.stdin.take().ok_or("missing input pipe")?.write_all(page.as_bytes())?;
    let done = child.wait_with_output()?;
    assert!(done.status.success() && done.stderr.is_empty(), "{}", String::from_utf8_lossy(&done.stderr));
    let bytes = fs::read(&picture)?;
    fs::remove_file(&picture)?;
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info()?;
    let mut pixels = vec![0; reader.output_buffer_size().ok_or("a picture's size")?];
    reader.next_frame(&mut pixels)?;
    Ok(pixels)
}

#[test]
fn the_executable_draws_chinese_japanese_and_korean() -> Result {
    // A character no face has draws the box; one a face has does not.
    let missing = drawn("missing", "\u{10ffff}")?;
    let texts = [("chinese", "\u{4e2d}"), ("japanese", "\u{3042}"), ("korean", "\u{d55c}"), ("latin", "A")];
    let mut pictures = vec![missing];
    for (name, text) in texts {
        let picture = drawn(name, text)?;
        assert!(!pictures.contains(&picture), "{name} draws its own glyph");
        pictures.push(picture);
    }
    Ok(())
}

#[test]
fn the_executable_holds_no_font() -> Result {
    let program = fs::read(env!("CARGO_BIN_EXE_kition-html"))?;
    let files = kition_resources::RepositoryFiles::of(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))?;
    for path in files.paths() {
        let font = files.read(path)?;
        // A stretch from its middle, where outlines are: no other file has the same.
        let part = font.get(font.len() / 2..font.len() / 2 + 64).ok_or("a font of some size")?;
        assert!(!program.windows(part.len()).any(|window| window == part), "{path} is compiled in");
    }
    Ok(())
}
