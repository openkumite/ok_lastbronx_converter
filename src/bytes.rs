//! Big-endian reads that fail instead of panicking, and Saturn RGB555 colors.
use anyhow::{Context, Result};

pub fn at(d: &[u8], o: usize, n: usize) -> Result<&[u8]> {
    o.checked_add(n)
        .and_then(|end| d.get(o..end))
        .with_context(|| format!("offset {o:#x}+{n:#x} is outside the file ({:#x} bytes)", d.len()))
}
/// `N` bytes at `o`.
pub fn array<const N: usize>(d: &[u8], o: usize) -> Result<[u8; N]> {
    Ok(at(d, o, N)?.try_into()?)
}
pub fn u8(d: &[u8], o: usize) -> Result<u8> {
    array(d, o).map(u8::from_be_bytes)
}
pub fn u16(d: &[u8], o: usize) -> Result<u16> {
    array(d, o).map(u16::from_be_bytes)
}
pub fn i16(d: &[u8], o: usize) -> Result<i16> {
    Ok(u16(d, o)? as i16)
}
pub fn u32(d: &[u8], o: usize) -> Result<u32> {
    array(d, o).map(u32::from_be_bytes)
}
pub fn i32(d: &[u8], o: usize) -> Result<i32> {
    Ok(u32(d, o)? as i32)
}
/// A u32 used as an offset or a count.
pub fn word(d: &[u8], o: usize) -> Result<usize> {
    Ok(u32(d, o)? as usize)
}
/// A 16.16 fixed-point number.
pub fn fixed(d: &[u8], o: usize) -> Result<f32> {
    Ok(i32(d, o)? as f32 / 65536.0)
}
pub fn rgb(c: u16) -> [u8; 3] {
    [0, 5, 10].map(|s| ((u32::from(c) >> s & 31) * 255 / 31) as u8)
}
pub fn palette(d: &[u8], o: usize, n: usize) -> Result<Vec<[u8; 3]>> {
    (0..n).map(|i| Ok(rgb(u16(d, o + 2 * i)?))).collect()
}
/// 4-bit pixels, high nibble first.
pub fn nibbles(d: &[u8]) -> Vec<u8> {
    d.iter().flat_map(|b| [b >> 4, b & 15]).collect()
}
