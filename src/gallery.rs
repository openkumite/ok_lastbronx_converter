//! The gallery in a pack's folder: `index.html`, opened with a double-click. A page opened from disk may not fetch files,
//! so each model has a script beside it with the same data; browsers cannot play the disc's movies, so ffmpeg makes MP4.
use anyhow::{Context, Result, anyhow, ensure};
use ok_converter_common::io::{StdFs, Vfs, print_line};
use ok_lastbronx_converter::pack;
use serde_json::Value;
use std::process::{Command, Stdio};

pub fn write(fs: &StdFs) -> Result<()> {
    let m = pack::manifest(fs).with_context(|| format!("{} holds no pack of this game", fs.0.display()))?;
    ensure!(m.get("format") == Some(&pack::FORMAT.into()), "the pack is of another version: make it again");
    for (name, contents) in [
        ("index.html", include_str!("../gallery/index.html")),
        ("gallery.css", include_str!("../gallery/gallery.css")),
        ("viewer.js", include_str!("../gallery/viewer.js")),
        ("gallery.js", include_str!("../gallery/gallery.js")),
        ("catalog.js", &format!("window.BRONX={m};\n")),
    ] {
        fs.write(name, contents.as_bytes())?;
    }
    let list = |v: &Value, key: &str| v.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
    let files = |list: &[Value]| -> Vec<String> {
        list.iter().filter_map(|e| Some(e.get("file")?.as_str()?.to_string())).collect()
    };
    let models: Vec<_> = list(&m, "fighters").iter().flat_map(|f| list(f, "models")).collect();
    for file in files(&models).into_iter().chain(files(&list(&m, "arenas"))) {
        fs.write(&format!("{file}.js"), format!("glb({file:?},\"{}\")", base64(&fs.read(&file)?)).as_bytes())?;
    }
    let movies = files(&list(&m, "movies"));
    std::thread::scope(|s| {
        let threads: Vec<_> = movies.iter().map(|file| s.spawn(move || movie(fs, file))).collect();
        threads.into_iter().try_for_each(|t| t.join().map_err(|_| anyhow!("a movie's thread panicked"))?)
    })?;
    print_line(&format!("[lastbronx] gallery: {}", fs.path("index.html").display()));
    Ok(())
}

fn movie(fs: &StdFs, file: &str) -> Result<()> {
    let (mp4, part) = (file.replace(".AVI", ".mp4"), file.replace(".AVI", ".part.mp4"));
    if fs.exists(&mp4) {
        return Ok(());
    }
    let out = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-i"])
        .arg(fs.path(file))
        // The movies are converted side by side.
        .args(["-c:v", "libx264", "-crf", "16", "-preset", "medium", "-pix_fmt", "yuv420p", "-threads", "2"])
        // FFmpeg's default AAC search never ends on EDYO.AVI.
        .args(["-c:a", "aac", "-aac_coder", "fast", "-b:a", "192k", "-movflags", "+faststart"])
        .arg(fs.path(&part))
        .stdout(Stdio::null())
        .output()
        .context("the gallery's movies need ffmpeg with H.264 (libx264) and AAC: cannot start it")?;
    ensure!(out.status.success(), "ffmpeg failed on {file}: {}", String::from_utf8_lossy(&out.stderr));
    std::fs::rename(fs.path(&part), fs.path(&mp4))?;
    Ok(())
}

fn base64(d: &[u8]) -> String {
    const SET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(d.len().div_ceil(3) * 4);
    for c in d.chunks(3) {
        let n = c.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - c.len()));
        for i in 0..4 {
            let digit = SET.get((n >> (18 - 6 * i) & 63) as usize).filter(|_| i <= c.len());
            out.push(digit.map_or('=', |b| char::from(*b)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_padding() {
        assert_eq!(["", "f", "fo", "foo"].map(|s| super::base64(s.as_bytes())), ["", "Zg==", "Zm8=", "Zm9v"]);
    }
}
