//! The disc's files, through the shared ISO 9660 reader. That reads one Mode 2 track; here the directory is on a Mode 1
//! track and the files go on over a Mode 2 track, so it is given both as one, each sector's data where Mode 2 has it.
use anyhow::{Context, Result, ensure};
use ok_converter_common::disc::{Disc, Iso, Track, sector::RAW};
use ok_converter_common::io::{DiscFile, ReadSeek};
use std::io::{Error, ErrorKind, Read, Seek, SeekFrom};
use std::ops::Range;

struct DataTracks(Vec<Track>);

impl DiscFile for DataTracks {
    fn name(&self) -> String {
        self.0.first().map(DiscFile::name).unwrap_or_default()
    }
    fn open(&self) -> Result<Box<dyn ReadSeek>> {
        let tracks = self.0.iter().map(|t| Ok((t.lba..t.lba + t.len(), t.open()?))).collect::<Result<_>>()?;
        Ok(Box::new(Sectors { tracks, pos: 0, current: None, raw: [0; RAW] }))
    }
}

struct Sectors {
    tracks: Vec<(Range<u64>, Box<dyn ReadSeek>)>,
    pos: u64,
    /// The disc address of the sector in `raw`.
    current: Option<u64>,
    raw: [u8; RAW],
}

impl Read for Sectors {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let (n, skip) = (self.pos / RAW as u64, (self.pos % RAW as u64) as usize);
        if self.current != Some(n) {
            let Some((range, track)) = self.tracks.iter_mut().find(|t| t.0.contains(&n)) else { return Ok(0) };
            self.current = None;
            track.seek(SeekFrom::Start((n - range.start) * RAW as u64))?;
            track.read_exact(&mut self.raw)?;
            if self.raw[15] == 1 {
                self.raw.copy_within(16..16 + 2048, 24);
            }
            self.current = Some(n);
        }
        let got = self.raw.get(skip..).unwrap_or_default().read(buf)?;
        self.pos += got as u64;
        Ok(got)
    }
}

impl Seek for Sectors {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let SeekFrom::Start(pos) = to else { return Err(Error::from(ErrorKind::Unsupported)) };
        self.pos = pos;
        Ok(pos)
    }
}

pub struct Files(Iso);

impl Files {
    pub fn open(disc: &Disc) -> Result<Files> {
        let files = Files(Iso::open(&DataTracks(disc.tracks.iter().filter(|t| !t.audio).cloned().collect()))?);
        for name in files.names() {
            // The names become output paths.
            let plain = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c == b'.';
            let safe = name.split('/').all(|part| !part.starts_with('.') && part.bytes().all(plain));
            ensure!(safe, "unexpected file name {name:?} on the disc");
        }
        Ok(files)
    }

    /// The product number in the disc's header.
    pub fn product(&mut self) -> Result<String> {
        let header = self.0.sector(0)?;
        Ok(String::from_utf8_lossy(header.get(32..42).unwrap_or_default()).trim().to_string())
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.files.iter().map(|f| f.0.as_str())
    }

    pub fn read(&mut self, name: &str) -> Result<Vec<u8>> {
        let (lba, size) = self.0.find(name).with_context(|| format!("the disc has no {name}"))?;
        ensure!(size <= 200_000_000, "{name} is too large ({size} bytes)");
        let data = self.0.read_file(lba, size)?;
        ensure!(data.len() == size as usize, "{name} is cut short: the image may be incomplete");
        Ok(data)
    }
}
