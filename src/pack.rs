//! The pack made from the player's disc:
//!
//! ```text
//! manifest.json                      {"pack": "lastbronx", "format", "source", "fingerprint", ...}, written last
//! assets/models/<fighter>_<n>.glb    a fighter's costume 1, costume 2 or metal model, with its texture and every motion
//! assets/arenas/ST<n>.glb            an arena; ST<n>_<layer>.png: its layers
//! assets/textures, images, vfx       PNG: the fighters' textures; paintings, emblems and menu graphics; hit effects
//! assets/music                       FLAC: the CD audio
//! assets/voices, sfx                 WAV
//! assets/movies                      the disc's own AVI (TrueMotion 1)
//! assets/raw                         the disc's other files, as they are
//! ```
//!
//! The manifest's lists: `fighters` [{code, name, weapon, models}], `arenas`, `music`, `movies`, `voices`, `sfx`, `vfx`,
//! `images` and `resources` (every file of the disc); a `file` is a path in the pack. The fingerprint (FNV-1a 64 of
//! every file's path and bytes, in the order of the conversion) names the conversion.

use crate::{disc::Files, exe::Exe, fighter, media, motion, pixels, stage};
use anyhow::{Context, Result, anyhow, ensure};
use ok_converter_common::disc::{Disc, Track};
use ok_converter_common::io::{Ctx, DiscFile, Vfs};
use ok_converter_common::psx;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::io::Read;
use std::sync::atomic::{AtomicUsize, Ordering};

pub const KIND: &str = "lastbronx";
/// The pack's layout and content version: raised when a pack made before has to be made again.
pub const FORMAT: i64 = 1;
const PRODUCT: &str = "MK-81078";
/// The manifest's lists of files.
const LISTS: [&str; 8] = ["arenas", "music", "movies", "voices", "sfx", "vfx", "images", "resources"];

/// The manifest of a finished pack of this game (of any format).
pub fn manifest(fs: &dyn Vfs) -> Option<Value> {
    let manifest: Value = serde_json::from_slice(&fs.read("manifest.json").ok()?).ok()?;
    (manifest.get("pack")? == KIND).then_some(manifest)
}

/// Opens the disc's files, if it is this game's.
pub fn open(disc: &Disc) -> Result<Files> {
    let mut files = Files::open(disc)?;
    let product = files.product()?;
    ensure!(product == PRODUCT, "not Last Bronx USA ({PRODUCT}): the disc says {product:?}");
    Ok(files)
}

/// Converts the disc into a pack in `ctx.out`, emptied first. Returns the manifest. The output does not depend on
/// `ctx.jobs`; with 1 no thread is started. `ok_converter_common::io::Without` leaves parts out (`assets/raw`, ...).
pub fn convert(ctx: &Ctx, disc: &Disc) -> Result<Value> {
    let mut files = open(disc)?;
    let mut data = BTreeMap::new();
    for path in files.names().map(str::to_string).collect::<Vec<_>>() {
        let name = path.rsplit('/').next().unwrap_or(&path).to_string();
        ensure!(data.insert(name, files.read(&path)?).is_none(), "the disc has two files of one name: {path}");
    }
    let get = |name: &str| data.get(name).map(Vec::as_slice).with_context(|| format!("the disc has no {name}"));
    let exe = &Exe(get("LB.EXE")?.to_vec());
    // The tables are read at fixed addresses, so the program must be this one.
    ensure!(fighter::file(exe, 0, 0).is_ok_and(|f| f.0 == "F11P.BIN"), "LB.EXE is not the one of {PRODUCT}");

    let mut motions = vec![];
    for f in &fighter::FIGHTERS {
        let codes = fighter::FIGHTERS.iter().map(|f| f.code);
        for bank in ["BAS"].into_iter().chain(codes).chain(["END"]) {
            let name = format!("{}_{bank}.BIN", f.code);
            for (n, motion) in motion::bank(get(&name)?).context(name)?.into_iter().enumerate() {
                motions.push((f.code, fighter::Clip { name: format!("{bank}_{n:03}"), motion }));
            }
        }
    }
    ctx.log(&format!("[lastbronx] {}: {} files, {} motions", disc.image, data.len(), motions.len()));
    ctx.out.remove_all("")?;

    // The longest jobs first; the manifest keeps their order.
    let mut jobs: Vec<Job> = vec![];
    for (i, f) in fighter::FIGHTERS.iter().enumerate() {
        for v in 0..fighter::MODELS.len() {
            let clips = motions.iter().filter(|m| m.0 == f.code).map(|m| &m.1).collect::<Vec<_>>();
            jobs.push(Box::new(move |w| {
                let (name, tables) = fighter::file(exe, i, v)?;
                let (glb, png, mut info) = fighter::convert(exe, f, v, get(&name)?, tables, &clips)?;
                if let Some(info) = info.as_object_mut() {
                    let stem = format!("{}_{}", f.code, v + 1);
                    info.insert("file".into(), json!(w.save(format!("models/{stem}.glb"), &glb)?));
                    info.insert("texture".into(), json!(w.save(format!("textures/{stem}.png"), &png)?));
                }
                w.add("models", info);
                Ok(())
            }));
        }
    }
    for t in disc.tracks.iter().filter(|t| t.audio) {
        jobs.push(Box::new(move |w| {
            let pcm = track(t)?;
            let file = w.save(format!("music/track_{:02}.flac", t.number), &psx::flac(&pcm)?)?;
            let seconds = pcm.samples.len() / 2 / 44100;
            w.add("music", json!({"name": format!("Track {:02}", t.number), "file": file, "seconds": seconds}));
            Ok(())
        }));
    }
    for i in 0..stage::COUNT {
        jobs.push(Box::new(move |w| {
            let s = stage::Stage::read(exe, i)?;
            let [back, floor] = &s.files;
            let arena = stage::convert(&s, i, get(back)?, get(floor)?).with_context(|| s.name.clone())?;
            let file = w.save(format!("arenas/ST{}.glb", i + 1), &arena.glb)?;
            let mut images = vec![];
            for (name, png) in &arena.images {
                images.push(json!([name, w.save(format!("arenas/ST{}_{name}.png", i + 1), png)?]));
            }
            w.add("arenas", json!({"name": s.name, "file": file, "images": images}));
            Ok(())
        }));
    }
    for (name, d) in &data {
        jobs.push(Box::new(move |w| file(w, name, d).with_context(|| name.clone())));
    }

    let mut fingerprint = FNV;
    let mut lists = Map::new();
    LISTS.iter().for_each(|list| drop(lists.insert(list.to_string(), json!([]))));
    let mut models = vec![];
    for w in run(ctx, &jobs)? {
        fingerprint = w.files.iter().fold(fingerprint, |h, f| fnv(h, &f.to_le_bytes()));
        for (list, entry) in w.entries {
            match lists.get_mut(list) {
                Some(Value::Array(list)) => list.push(entry),
                _ => models.push(entry),
            }
        }
    }
    let fighters: Vec<_> = fighter::FIGHTERS
        .iter()
        .zip(models.chunks(fighter::MODELS.len()))
        .map(|(f, models)| json!({"code": f.code, "name": f.name, "weapon": f.weapon, "models": models}))
        .collect();
    let mut manifest = json!({
        "pack": KIND,
        "format": FORMAT,
        "source": PRODUCT,
        "fingerprint": format!("{fingerprint:016x}"),
        "fighters": fighters,
    });
    if let Some(m) = manifest.as_object_mut() {
        m.extend(lists);
    }
    ctx.out.write("manifest.json", &serde_json::to_vec(&manifest)?)?;
    ctx.log(&format!("[lastbronx] {} fighters, {} arenas, {fingerprint:016x}", fighters.len(), stage::COUNT));
    Ok(manifest)
}

type Job<'a> = Box<dyn Fn(&mut Writer) -> Result<()> + Sync + 'a>;

/// Writes a job's files and keeps its entries of the manifest.
struct Writer<'a> {
    out: &'a dyn Vfs,
    /// Each written file's hash, its path's first.
    files: Vec<u64>,
    entries: Vec<(&'static str, Value)>,
}

impl Writer<'_> {
    /// Writes `assets/<path>` and returns that path.
    fn save(&mut self, path: String, data: &[u8]) -> Result<String> {
        let path = format!("assets/{path}");
        self.out.write(&path, data)?;
        self.files.push(fnv(fnv(FNV, path.as_bytes()), data));
        Ok(path)
    }

    fn add(&mut self, list: &'static str, entry: Value) {
        self.entries.push((list, entry));
    }
}

/// Runs the jobs on `ctx.jobs` threads; what they made, in the jobs' order.
fn run<'a>(ctx: &Ctx<'a>, jobs: &[Job]) -> Result<Vec<Writer<'a>>> {
    let (next, out) = (AtomicUsize::new(0), ctx.out);
    let work = || -> Result<Vec<(usize, Writer<'a>)>> {
        let mut done = vec![];
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            let Some(job) = jobs.get(i) else { return Ok(done) };
            let mut w = Writer { out, files: vec![], entries: vec![] };
            // The first failure leaves the other threads nothing to start.
            job(&mut w).inspect_err(|_| next.store(jobs.len(), Ordering::Relaxed))?;
            done.push((i, w));
        }
    };
    let mut done = if ctx.jobs <= 1 {
        work()?
    } else {
        std::thread::scope(|s| {
            let threads: Vec<_> = (0..ctx.jobs.min(jobs.len())).map(|_| s.spawn(work)).collect();
            let joined = threads.into_iter().map(|t| t.join().map_err(|_| anyhow!("a conversion thread panicked"))?);
            joined.collect::<Result<Vec<_>>>()
        })?
        .into_iter()
        .flatten()
        .collect()
    };
    done.sort_by_key(|(i, _)| *i);
    Ok(done.into_iter().map(|(_, w)| w).collect())
}

const FNV: u64 = 0xcbf2_9ce4_8422_2325;

fn fnv(hash: u64, b: &[u8]) -> u64 {
    b.iter().fold(hash, |h, &c| (h ^ c as u64).wrapping_mul(0x0100_0000_01b3))
}

fn track(t: &Track) -> Result<psx::Pcm> {
    let mut raw = vec![];
    t.open()?.read_to_end(&mut raw)?;
    let samples = raw.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect();
    Ok(psx::Pcm { rate: 44100, channels: 2, samples })
}

/// A file of the disc, and what it becomes.
fn file(w: &mut Writer, name: &str, d: &[u8]) -> Result<()> {
    let stem = name.split('.').next().unwrap_or(name);
    let folder = if name.ends_with(".AVI") { "movies" } else { "raw" };
    let path = w.save(format!("{folder}/{name}"), d)?;
    w.add("resources", json!({"name": name, "file": path, "bytes": d.len()}));
    if folder == "movies" {
        w.add("movies", json!({"name": movie_title(stem), "file": path}));
    } else if name == "CMNSPR.BIN" {
        effects(w, d)?;
    } else if media::is_voice(name) {
        let file = w.save(format!("voices/{stem}.wav"), &media::wav(&media::pcm(d)))?;
        let seconds = d.len() / 2 / media::RATE as usize;
        w.add("voices", json!({"name": voice_title(stem), "file": file, "seconds": seconds}));
    } else if name.ends_with(".SND") {
        for (i, s) in media::sounds(d).unwrap_or_default().iter().enumerate() {
            let file = w.save(format!("sfx/{stem}_{i:02}.wav"), &media::wav(s))?;
            w.add("sfx", json!({"name": format!("{stem} {i:02}"), "file": file}));
        }
    } else if let Some((im, kind)) = picture(d) {
        let file = w.save(format!("images/{stem}.png"), &pixels::png(&im)?)?;
        w.add("images", json!({"name": stem, "file": file, "kind": kind, "size": [im.width(), im.height()]}));
    }
    Ok(())
}

fn picture(d: &[u8]) -> Option<(image::RgbaImage, &'static str)> {
    if let Some(im) = media::painting(d) {
        return Some((im, "Painting"));
    }
    let all = media::pieces(d)?;
    let kind = if matches!(all.as_slice(), [one] if one.width() == 704) { "Emblem" } else { "Menu" };
    Some((pixels::atlas(&all).0, kind))
}

fn effects(w: &mut Writer, d: &[u8]) -> Result<()> {
    let mut files = vec![];
    for (i, im) in media::effects(d)?.iter().enumerate() {
        files.push(w.save(format!("vfx/{i:02}.png"), &pixels::png(im)?)?);
    }
    ensure!(files.len() == 52, "expected 52 effect sprites, found {}", files.len());
    for (name, range) in [("Sparks", 14..30), ("Flash", 30..36), ("Burst", 36..42)] {
        let frames = files.get(range).unwrap_or_default();
        w.add("vfx", json!({"name": name, "file": frames.first(), "frames": frames}));
    }
    for (i, file) in files.iter().enumerate().filter(|(i, _)| !(14..42).contains(i)) {
        w.add("vfx", json!({"name": format!("Sprite {i:02}"), "file": file}));
    }
    Ok(())
}

/// `OP`, or `ED` and the first letters of a fighter's name.
fn movie_title(stem: &str) -> String {
    let who = ["Joe", "Kurosawa", "Lisa", "Nagi", "Red Eye", "Tommy", "Yoko", "Yusaku", "Zaimoku"];
    match stem.strip_prefix("ED") {
        Some(end) => {
            let who = who.iter().find(|w| w.to_ascii_uppercase().starts_with(end));
            format!("Ending · {}", who.unwrap_or(&end))
        }
        None => "Opening".into(),
    }
}

/// `SR_BOKW1`: fighter, W win or L lose, number.
fn voice_title(stem: &str) -> String {
    let spoken = |f: &fighter::Fighter| Some((f.name, stem.strip_prefix("SR_")?.strip_prefix(f.code)?));
    let Some((who, rest)) = fighter::FIGHTERS.iter().find_map(spoken) else { return stem.into() };
    let kind = match rest.chars().next() {
        Some('W') => "win",
        Some('L') => "lose",
        _ => "scene",
    };
    format!("{who} · {kind} {}", rest.get(1..).unwrap_or_default()).trim_end().into()
}
