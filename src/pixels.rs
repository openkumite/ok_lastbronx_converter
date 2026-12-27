//! RGBA images, the texture atlas and PNG output.
use anyhow::{Context, Result};
use image::{ImageFormat, RgbaImage};
use std::io::Cursor;

pub fn png(im: &RgbaImage) -> Result<Vec<u8>> {
    let mut out = Cursor::new(vec![]);
    im.write_to(&mut out, ImageFormat::Png)?;
    Ok(out.into_inner())
}

/// Indexed pixels to RGBA. `clear` makes index 0 transparent.
pub fn indexed(w: usize, h: usize, px: &[u8], pal: &[[u8; 3]], clear: bool) -> Result<RgbaImage> {
    let data = px
        .iter()
        .take(w * h)
        .flat_map(|&i| {
            let [r, g, b] = pal.get(i as usize).copied().unwrap_or_default();
            [r, g, b, if clear && i == 0 { 0 } else { 255 }]
        })
        .collect();
    RgbaImage::from_raw(w as u32, h as u32, data).context("an image is cut short")
}

/// Packs tiles in rows with their edge pixels repeated once around, so nearest sampling never meets a neighbor.
/// Returns the sheet and each tile's top-left corner.
pub fn atlas(tiles: &[RgbaImage]) -> (RgbaImage, Vec<[u32; 2]>) {
    let width = tiles.iter().map(|t| t.width() + 2).max().unwrap_or(0).max(512);
    let mut order: Vec<_> = tiles.iter().enumerate().collect();
    order.sort_by_key(|(_, t)| std::cmp::Reverse((t.height(), t.width())));
    let mut at = vec![];
    let (mut x, mut y, mut row) = (0, 0, 0);
    for (i, tile) in order {
        let (w, h) = (tile.width() + 2, tile.height() + 2);
        if x + w > width {
            (x, y, row) = (0, y + row, 0);
        }
        at.push((i, [x + 1, y + 1]));
        x += w;
        row = row.max(h);
    }
    at.sort_unstable();
    let at: Vec<_> = at.into_iter().map(|(_, corner)| corner).collect();
    let mut sheet = RgbaImage::new(width, (y + row).max(1));
    for (tile, [x, y]) in tiles.iter().zip(&at) {
        let (w, h) = tile.dimensions();
        for ty in 0..h + 2 {
            for tx in 0..w + 2 {
                let p = tile.get_pixel(tx.saturating_sub(1).min(w - 1), ty.saturating_sub(1).min(h - 1));
                sheet.put_pixel(x - 1 + tx, y - 1 + ty, *p);
            }
        }
    }
    (sheet, at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn atlas_keeps_tiles_apart() {
        let tiles: Vec<_> = (1..60u8)
            .map(|i| RgbaImage::from_pixel(8 * (1 + u32::from(i) % 8), 8 + u32::from(i), Rgba([i, 0, 0, 255])))
            .collect();
        let (sheet, at) = atlas(&tiles);
        for (t, [x, y]) in tiles.iter().zip(at) {
            let corners = [(x - 1, y - 1), (x + t.width(), y + t.height()), (x, y)];
            assert!(corners.iter().all(|&(x, y)| sheet.get_pixel(x, y) == t.get_pixel(0, 0)));
        }
    }
}
