//! Voices, sound banks, effect sprites and pictures.
use crate::{bytes::*, pixels};
use anyhow::{Result, ensure};
use image::RgbaImage;

/// Voices are headerless. The rate fits the speakers' pitch, and is where the sound sequences play the 44,100 Hz
/// base note 60 (note 36).
pub const RATE: u32 = 11025;

pub fn wav(samples: &[i16]) -> Vec<u8> {
    let len = (samples.len() * 2) as u32;
    let mut d = b"RIFF".to_vec();
    d.extend((36 + len).to_le_bytes());
    d.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    d.extend(RATE.to_le_bytes());
    d.extend((RATE * 2).to_le_bytes());
    d.extend(b"\x02\0\x10\0data");
    d.extend(len.to_le_bytes());
    d.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
    d
}

pub fn pcm(d: &[u8]) -> Vec<i16> {
    d.as_chunks::<2>().0.iter().map(|b| i16::from_be_bytes(*b)).collect()
}

/// `SR_*` and speech files such as `Y_01`, by name.
pub fn is_voice(name: &str) -> bool {
    name.starts_with("SR_") || matches!(name.as_bytes(), [_, b'_', n, _, ..] if n.is_ascii_digit())
}

/// The samples of a sound file: a tone bank, or a fighter's cries, whose bank lies behind as many sequences as it has
/// samples, each of which plays one. `None` for the sequence files that share the extension.
pub fn sounds(d: &[u8]) -> Option<Vec<Vec<i16>>> {
    bank(d).or_else(|| {
        let count = usize::from(u16(d, 0).ok().filter(|n| (1..32).contains(n))?);
        (2..0x400).step_by(2).find_map(|at| bank(d.get(at..)?).filter(|all| all.len() == count))
    })
}

/// The samples of an SCSP tone bank.
fn bank(d: &[u8]) -> Option<Vec<Vec<i16>>> {
    let mixer = u16(d, 0).ok()? as usize;
    if mixer < 10 || !mixer.is_multiple_of(2) || !(1..4).all(|i| u16(d, 2 * i).is_ok_and(|v| v as usize > mixer)) {
        return None;
    }
    let mut seen = vec![];
    let mut out = vec![];
    for i in 0..(mixer - 8) / 2 {
        let voice = u16(d, 8 + 2 * i).ok()? as usize;
        for layer in 0..=u8(d, voice + 2).ok()? as usize {
            let l: [u8; 32] = array(d, voice + 4 + 32 * layer).ok()?;
            let start = word(&l, 2).ok()? & 0x7ffff;
            let count = u16(&l, 8).ok()? as usize;
            let bits8 = l[3] & 0x10 != 0;
            if count == 0 || seen.contains(&start) {
                continue;
            }
            seen.push(start);
            let samples = d.get(start..)?;
            out.push(if bits8 {
                samples.iter().take(count).map(|b| i16::from(*b as i8) << 8).collect()
            } else {
                pcm(samples.get(..count * 2).unwrap_or(samples))
            });
        }
    }
    (!out.is_empty()).then_some(out)
}

/// The hit effects of `CMNSPR.BIN`.
/// shortcut: shades of gray by color index, white being the hottest; use the game's palette once it is found.
pub fn effects(d: &[u8]) -> Result<Vec<RgbaImage>> {
    let gray: Vec<_> = (0..16u8).map(|i| [i * 17; 3]).collect();
    let mut out = vec![];
    for i in 0.. {
        let (t, p) = (0xf960 + 8 * i, 0xfb08 + 8 * i);
        let (w, h) = (u16(d, t)? as usize, u16(d, t + 2)? as usize);
        if w == 0 {
            break;
        }
        ensure!(w <= 512 && h <= 256 && u16(d, p)? as usize == i, "bad effect sprite {i}");
        let mut px = nibbles(at(d, word(d, p + 4)?, w * h / 2)?);
        // The animated sprites mark empty line ends with the video chip's end code, 15.
        if w == 64 {
            px.iter_mut().filter(|v| **v == 15).for_each(|v| *v = 0);
        }
        out.push(pixels::indexed(w, h, &px, &gray, true)?);
    }
    Ok(out)
}

/// 704x448 paintings after a 256-color palette.
pub fn painting(d: &[u8]) -> Option<RgbaImage> {
    let px = d.get(512..).filter(|p| p.len() == 704 * 448)?;
    pixels::indexed(704, 448, px, &palette(d, 0, 256).ok()?, false).ok()
}

/// Menu graphics and gang emblems: a cell count, 4-bit cells, a palette of varying length, then pieces as
/// `width, height, entries`, each on a 4-byte boundary. The palette ends where the pieces fill the rest exactly.
pub fn pieces(d: &[u8]) -> Option<Vec<RgbaImage>> {
    let n = word(d, 0).ok().filter(|n| (1..8192).contains(n))?;
    let mut cells = nibbles(d.get(4..4 + n * 32)?);
    let rest = d.get(4 + n * 32..)?;
    let (colors, maps, last) = (4..=128).step_by(2).find_map(|colors| {
        let (mut o, mut last, mut maps) = (2 * colors, 0, vec![]);
        while rest.get(o..)?.iter().any(|b| *b != 0) {
            let (w, h) = (u16(rest, o).ok()? as usize, u16(rest, o + 2).ok()? as usize);
            if w == 0 || h == 0 || w > 128 || h > 64 {
                return None;
            }
            let map = at(rest, o + 4, 2 * w * h).ok()?;
            last =
                map.as_chunks::<2>().0.iter().map(|e| u16::from_be_bytes(*e) as usize & 0x3ff).fold(last, usize::max);
            maps.push((w, map));
            o = (o + 4 + 2 * w * h).next_multiple_of(4).min(rest.len());
        }
        (!maps.is_empty() && last <= n).then_some((colors, maps, last))
    })?;
    // Some files count cells from 1.
    if last == n {
        cells.splice(0..0, [0; 64]);
    }
    let palette = palette(rest, 0, colors).ok()?;
    maps.into_iter().map(|(w, map)| piece(map, w, &cells, &palette)).collect()
}

fn piece(map: &[u8], w: usize, cells: &[u8], palette: &[[u8; 3]]) -> Option<RgbaImage> {
    let h = map.len() / 2 / w;
    let mut im = RgbaImage::new(w as u32 * 8, h as u32 * 8);
    for (x, y, p) in im.enumerate_pixels_mut() {
        let (x, y) = (x as usize, y as usize);
        let e = u16(map, 2 * (y / 8 * w + x / 8)).ok()? as usize;
        let x = (x % 8) ^ if e & 0x400 != 0 { 7 } else { 0 };
        let y = (y % 8) ^ if e & 0x800 != 0 { 7 } else { 0 };
        let v = *cells.get((e & 0x3ff) * 64 + y * 8 + x)? as usize;
        if v != 0 {
            // Some maps name palettes that another file loads.
            let [r, g, b] = palette.get((e >> 12) * 16 + v).or(palette.get(v)).copied().unwrap_or_default();
            *p = image::Rgba([r, g, b, 255]);
        }
    }
    Some(im)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn voices_by_name() {
        assert!(["SR_BOKW1.BIN", "Y_01.BIN", "N_123.BIN"].iter().all(|n| is_voice(n)));
        assert!(["J_E.BIN", "S_OPT1_E.BIN", "ST1_N.BIN"].iter().all(|n| !is_voice(n)));
    }

    #[test]
    fn bad_files_are_refused() {
        assert!(bank(&[0; 64]).is_none());
        assert!(sounds(&[0; 64]).is_none());
        assert!(bank(&[0, 10, 0, 20, 0, 20, 0, 20, 0xff, 0xff]).is_none());
        assert!(pieces(&[0, 0, 0, 1, 5]).is_none());
        assert!(effects(&[0; 100]).is_err());
    }

    #[test]
    fn cries_lie_behind_their_sequences() {
        // One voice of one layer: four samples of 16 bits, 48 bytes into the bank.
        let mut tones = vec![0, 10, 0, 20, 0, 20, 0, 20, 0, 12, 0, 0, 0, 0, 0, 0];
        tones.extend([0, 0, 0, 0, 0, 48, 0, 0, 0, 4]);
        tones.resize(48, 0);
        tones.extend([0, 1, 0, 2, 0, 3, 0, 4]);
        assert_eq!(bank(&tones), Some(vec![vec![1, 2, 3, 4]]));
        let mut file = vec![0, 1, 0, 0, 0, 6];
        file.resize(40, 0);
        file.extend(&tones);
        assert_eq!(sounds(&file), Some(vec![vec![1, 2, 3, 4]]));
        // (two sequences, and a sample for one)
        file[1] = 2;
        assert!(sounds(&file).is_none());
    }

    #[test]
    fn pieces_follow_a_palette_of_any_length() {
        let mut d = vec![0, 0, 0, 2];
        d.extend([0; 32]);
        d.extend([0x12; 32]);
        // Six colors, then 2x1 cells: empty, and cell 1 mirrored.
        for v in [0x8000u16, 0x801f, 0x83e0, 0xfc00, 0xffff, 0xffff, 2, 1, 0, 0x401] {
            d.extend(v.to_be_bytes());
        }
        let p = pieces(&d).unwrap();
        assert_eq!((p.len(), p[0].dimensions()), (1, (16, 8)));
        assert_eq!([0, 8, 9].map(|x| p[0].get_pixel(x, 0).0), [[0; 4], [0, 255, 0, 255], [255, 0, 0, 255]]);
    }
}
