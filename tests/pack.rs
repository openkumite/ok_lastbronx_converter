//! The pack end to end. Without the disc: zeros and a disc of another game give an error and leave the output as it was,
//! and files are read over a Mode 1 and a Mode 2 track. With it (`LASTBRONX_DISC`: the image, in any format the
//! converter reads): what it holds, every file the manifest names, the same bytes with one thread and with several, and
//! its files cut short or changed never a panic.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use ok_converter_common::disc::{Disc, Folder};
use ok_converter_common::io::{Ctx, DiscFile, Entry, ReadSeek, Vfs};
use ok_lastbronx_converter::{disc::Files, exe::Exe, fighter, media, motion, pack, stage};
use serde_json::Value;
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hasher};
use std::path::Path;
use std::sync::{Arc, Mutex};

#[derive(Clone)]
struct Mem(String, Vec<u8>);

impl DiscFile for Mem {
    fn name(&self) -> String {
        self.0.clone()
    }
    fn open(&self) -> anyhow::Result<Box<dyn ReadSeek>> {
        Ok(Box::new(std::io::Cursor::new(self.1.clone())))
    }
}

/// Image files in memory.
struct MemFolder(Vec<Mem>);

impl Folder for MemFolder {
    fn files(&self) -> Vec<(String, u64)> {
        self.0.iter().map(|f| (f.0.clone(), f.1.len() as u64)).collect()
    }
    fn file(&self, name: &str) -> Option<Arc<dyn DiscFile>> {
        self.0.iter().find(|f| f.0 == name).map(|f| Arc::new(f.clone()) as Arc<dyn DiscFile>)
    }
}

/// A pack in memory: each file's size and hash, and the manifest whole.
#[derive(Default)]
struct Hashed(Mutex<BTreeMap<String, (usize, u64)>>, Mutex<Vec<u8>>);

impl Vfs for Hashed {
    fn read(&self, path: &str) -> anyhow::Result<Vec<u8>> {
        anyhow::ensure!(path == "manifest.json" && self.exists(path), "no {path}");
        Ok(self.1.lock().unwrap().clone())
    }
    fn write(&self, path: &str, data: &[u8]) -> anyhow::Result<()> {
        let mut h = DefaultHasher::new();
        h.write(data);
        let old = self.0.lock().unwrap().insert(path.into(), (data.len(), h.finish()));
        assert!(old.is_none(), "{path} was written twice");
        if path == "manifest.json" {
            *self.1.lock().unwrap() = data.to_vec();
        }
        Ok(())
    }
    fn exists(&self, path: &str) -> bool {
        self.0.lock().unwrap().contains_key(path)
    }
    fn list(&self, _: &str) -> anyhow::Result<Vec<Entry>> {
        Ok(Vec::new())
    }
    fn remove_all(&self, path: &str) -> anyhow::Result<()> {
        self.0.lock().unwrap().retain(|p, _| !p.starts_with(path));
        Ok(())
    }
}

fn put(b: &mut Vec<u8>, at: usize, data: &[u8]) {
    b.resize(b.len().max(at + data.len()), 0);
    b[at..at + data.len()].copy_from_slice(data);
}

/// A disc of a Mode 1 track with the header and the directory, and a Mode 2 track with its one file.
fn disc(product: &str, name: &str, file: &[u8]) -> Disc {
    let mut sectors = vec![vec![]; 20];
    put(&mut sectors[0], 32, format!("{product:<10}").as_bytes());
    put(&mut sectors[16], 1, b"CD001");
    put(&mut sectors[16], 158, &18u32.to_le_bytes());
    put(&mut sectors[16], 166, &2048u32.to_le_bytes());
    let mut r = vec![0u8; 33];
    put(&mut r, 2, &20u32.to_le_bytes());
    put(&mut r, 10, &(file.len() as u32).to_le_bytes());
    r[32] = name.len() as u8;
    r.extend(name.as_bytes());
    r[0] = r.len() as u8;
    sectors[18] = r;
    sectors.extend(file.chunks(2048).map(<[u8]>::to_vec));
    let raw = |range: std::ops::Range<usize>, mode: u8, body: usize| {
        let mut image = vec![0; range.len() * 2352];
        for (i, s) in sectors[range].iter().enumerate() {
            image[i * 2352 + 15] = mode;
            put(&mut image, i * 2352 + body, s);
        }
        image
    };
    let cue = "FILE \"a.bin\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n\
               FILE \"b.bin\" BINARY\n  TRACK 02 MODE2/2352\n    INDEX 01 00:00:00\n";
    let files = MemFolder(vec![
        Mem("d.cue".into(), cue.into()),
        Mem("a.bin".into(), raw(0..20, 1, 16)),
        Mem("b.bin".into(), raw(20..sectors.len(), 2, 24)),
    ]);
    Disc::open(&files, "d.cue").unwrap()
}

fn convert(disc: &Disc, out: &Hashed, jobs: usize) -> anyhow::Result<Value> {
    pack::convert(&Ctx { out, log: &|_| {}, jobs }, disc)
}

#[test]
fn files_go_on_over_both_tracks() {
    let data: Vec<u8> = (0..5000u32).map(|i| (i % 251) as u8).collect();
    let mut files = Files::open(&disc("MK-81078", "A.BIN;1", &data)).unwrap();
    assert_eq!(files.names().collect::<Vec<_>>(), ["A.BIN"]);
    assert_eq!((files.product().unwrap(), files.read("A.BIN").unwrap()), ("MK-81078".into(), data));
    assert!(Files::open(&disc("MK-81078", "..\\A.BIN;1", b"x")).is_err());
}

#[test]
fn another_disc_is_an_error() {
    let out = Hashed::default();
    out.write("kept", b"a pack from before").unwrap();
    for (product, why) in [("MK-81000", "not Last Bronx USA"), ("MK-81078", "no LB.EXE")] {
        let e = convert(&disc(product, "A.BIN;1", b"x"), &out, 1).unwrap_err();
        assert!(format!("{e:#}").contains(why), "{e:#}");
    }
    // nothing was removed, nothing written; and that is no pack
    assert_eq!(out.0.lock().unwrap().len(), 1);
    assert!(pack::manifest(&out).is_none());
}

/// The player's disc, or `None`: the test does nothing.
fn real() -> Option<Disc> {
    let path = std::env::var_os("LASTBRONX_DISC")?;
    Some(Disc::open_path(Path::new(&path)).unwrap())
}

#[test]
fn the_whole_disc() {
    let Some(disc) = real() else { return };
    let (one, many) = (Hashed::default(), Hashed::default());
    let m = std::thread::scope(|s| {
        s.spawn(|| convert(&disc, &one, 1).unwrap());
        convert(&disc, &many, 4).unwrap()
    });
    let files = many.0.into_inner().unwrap();
    assert_eq!(one.0.into_inner().unwrap(), files);
    let count = |list: &str| m[list].as_array().unwrap().len();
    let lists = ["fighters", "arenas", "music", "movies", "voices", "sfx", "vfx", "images", "resources"];
    assert_eq!(lists.map(count), [9, 9, 22, 10, 64, 117, 27, 52, 418]);
    let fighters = m["fighters"].as_array().unwrap();
    let models: Vec<_> = fighters.iter().flat_map(|f| f["models"].as_array().unwrap()).collect();
    assert_eq!(models.len(), 27);
    assert_eq!(fighters.iter().map(|f| f["models"][0]["clips"].as_array().unwrap().len()).sum::<usize>(), 1618);
    let listed = lists[1..].iter().flat_map(|l| m[*l].as_array().unwrap()).chain(models);
    for entry in listed {
        let file = entry["file"].as_str().unwrap();
        assert!(files.contains_key(file), "{file} is not in the pack");
    }
}

/// Files cut short, and with bytes changed, give an error or something else, never a panic.
#[test]
fn damaged_files() {
    let Some(disc) = real() else { return };
    let read = |name: &str| read_any(&disc, name);
    let exe = Exe(read("LB.EXE"));
    let mut seed = 1u32;
    let mut damage = |d: &[u8], round: usize| {
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as usize % n.max(1)
        };
        let mut d = d.to_vec();
        if round.is_multiple_of(4) {
            d.truncate(next(d.len()));
        }
        for _ in 0..1 << round {
            let (near, far) = (next(512.min(d.len())), next(d.len()));
            for i in [near, far] {
                let v = next(256) as u8;
                d.get_mut(i).into_iter().for_each(|b| *b = v);
            }
        }
        d
    };
    let clip = fighter::Clip { name: "a".into(), motion: motion::bank(&read("TON_BAS.BIN")).unwrap().remove(0) };
    for (i, who) in fighter::FIGHTERS.iter().enumerate() {
        let (name, tables) = fighter::file(&exe, i, 0).unwrap();
        let (model, bank) = (read(&name), read(&format!("{}_BAS.BIN", who.code)));
        let s = stage::Stage::read(&exe, i).unwrap();
        let [back, floor] = s.files.clone().map(|f| read(&f));
        for round in 0..8 {
            let _ = fighter::convert(&exe, who, 0, &damage(&model, round), tables, &[&clip]);
            let broken = Exe(damage(&exe.0, round + 6));
            if let Ok((_, tables)) = fighter::file(&broken, i, 0) {
                let _ = fighter::convert(&broken, who, 0, &model, tables, &[&clip]);
            }
            let _ = motion::bank(&damage(&bank, round));
            let _ = stage::convert(&s, i, &damage(&back, round), &damage(&floor, round));
        }
    }
    for name in ["CMNSPR.BIN", "PMENU.BIN", "JOE_W.BIN", "DOGUMA.BIN"].map(read) {
        for round in 0..12 {
            let d = damage(&name, round);
            let _ = (media::effects(&d), media::pieces(&d), media::painting(&d), media::sounds(&d));
        }
    }
}

/// A file by its name, in whatever folder.
fn read_any(disc: &Disc, name: &str) -> Vec<u8> {
    let mut files = Files::open(disc).unwrap();
    let path = files.names().find(|p| p.rsplit('/').next() == Some(name)).unwrap().to_string();
    files.read(&path).unwrap()
}
