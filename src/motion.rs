//! Motion banks: per-frame delta-coded position and rotation tracks.
use crate::bytes::*;
use anyhow::{Result, ensure};

/// Tracks hold one value per frame, or a single value when constant.
pub struct Motion {
    pub frames: usize,
    /// 16.16 positions.
    pub pos: Vec<Vec<i32>>,
    /// Angles, 65536 to a turn.
    pub rot: Vec<Vec<i16>>,
}

pub fn bank(d: &[u8]) -> Result<Vec<Motion>> {
    let (mut o, mut out) = (0, vec![]);
    while d.get(o..).is_some_and(|rest| rest.len() >= 4 && rest.iter().any(|b| *b != 0)) {
        let (m, end) = motion(d, o)?;
        out.push(m);
        o = end.next_multiple_of(4);
    }
    Ok(out)
}

fn motion(d: &[u8], start: usize) -> Result<(Motion, usize)> {
    let (npos, nrot, frames) = (u8(d, start)? as usize, u8(d, start + 1)? as usize, u16(d, start + 2)? as usize);
    ensure!((npos == 3 || npos == 6) && (40..=64).contains(&nrot) && frames > 0, "bad motion header at {start:#x}");
    let mut o = start + 4;
    let lens = |o: usize, n: usize| (0..n).map(|i| i16(d, o + 2 * i)).collect::<Result<Vec<_>>>();
    let sizes = lens(o, npos)?;
    o += 2 * npos;
    let mut pos = vec![];
    for len in sizes {
        ensure!(len >= 2, "bad position track at {o:#x}");
        let end = o + 2 * len as usize;
        let mut v = i32(d, o)?;
        let mut track = vec![v];
        o += 4;
        while o < end {
            let w = i16(d, o)?;
            o += 2;
            if w == i16::MIN {
                v = i32(d, o)?;
                o += 4;
            } else {
                v = v.wrapping_add(i32::from(w) * 16);
            }
            track.push(v);
        }
        ensure!(o == end && (track.len() == 1 || track.len() == frames), "bad position track before {o:#x}");
        pos.push(track);
    }
    let sizes = lens(o, nrot)?;
    o += 2 * nrot;
    let mut rot = vec![];
    for len in sizes {
        if len < 0 {
            rot.push(vec![len.wrapping_mul(16)]);
            continue;
        }
        let end = o + len as usize;
        let mut v = i16(d, o)?;
        let mut track = vec![v];
        o += 2;
        while o < end {
            let b = u8(d, o)? as i8;
            if (-120..120).contains(&b) {
                v = v.wrapping_add(i16::from(b) * 16);
                o += 1;
            } else {
                v = i16(d, o)?.wrapping_mul(16);
                o += 2;
            }
            track.push(v);
        }
        ensure!(o == end && (track.len() == 1 || track.len() == frames), "bad rotation track before {o:#x}");
        rot.push(track);
    }
    Ok((Motion { frames, pos, rot }, o))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn delta_absolute_and_constant_tracks() {
        let mut d = vec![3, 40, 0, 3];
        for n in [2i16, 2, 6] {
            d.extend(n.to_be_bytes());
        }
        d.extend(65536i32.to_be_bytes());
        d.extend(0i32.to_be_bytes());
        d.extend(100i32.to_be_bytes());
        d.extend((-1i16).to_be_bytes());
        d.extend(i16::MIN.to_be_bytes());
        d.extend(7i32.to_be_bytes());
        // The third track is 2 + 1 + 3 words long.
        let sizes: Vec<i16> = std::iter::once(5).chain(std::iter::repeat_n(-4, 39)).collect();
        for n in sizes {
            d.extend(n.to_be_bytes());
        }
        d.extend(32760i16.to_be_bytes());
        d.push(1);
        d.extend(0x7801i16.to_be_bytes());
        let m = &bank(&d).unwrap()[0];
        assert_eq!(m.pos, [vec![65536], vec![0], vec![100, 84, 7]]);
        assert_eq!(m.rot[0], [32760, -32760, 0x7801i16.wrapping_mul(16)]);
        assert_eq!(m.rot[39], [-64]);
        d.truncate(d.len() - 1);
        assert!(bank(&d).is_err());
    }
}
