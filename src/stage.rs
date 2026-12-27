//! Arenas: three wrapped backdrop layers and a rotating floor (and ceiling) plane, rebuilt as a GLB.
use crate::{bytes::*, exe::Exe, fighter::SCALE, glb::*, pixels};
use anyhow::{Context, Result, ensure};
use image::RgbaImage;
use serde_json::json;
use std::f32::consts::TAU;

pub const COUNT: usize = 9;

pub struct Stage {
    pub name: String,
    pub files: [String; 2],
    maps: [usize; 3],
    floor_map: usize,
    /// The backdrop row that stands on the ground, per layer.
    ground: [f32; 3],
    /// Units per floor pixel.
    scale: f32,
    origin: [f32; 3],
    pages: [&'static [&'static [usize]]; 2],
}

/// The plane pages that make up the floor and the ceiling, row by row.
/// shortcut: arranged by matching the page edges, not read from the game's plane registers; ST3 leaves page 4 out.
const PAGES: [[&[&[usize]]; 2]; COUNT] = [
    [&[&[0]], &[]],
    [&[&[0]], &[]],
    [&[&[5, 0, 1, 5], &[5, 2, 3, 5]], &[&[8, 6, 7, 8]]],
    [&[&[0]], &[]],
    [&[&[0]], &[&[1], &[2], &[3], &[4]]],
    [&[&[0, 1], &[2, 3]], &[]],
    [&[&[0]], &[]],
    [&[&[0, 1], &[2, 3]], &[]],
    [&[&[0]], &[&[1]]],
];

impl Stage {
    pub fn read(exe: &Exe, i: usize) -> Result<Self> {
        let r = 0x60653c8 + 108 * i;
        let words = |k: usize| exe.word(r + 4 * k);
        let fixed = |k: usize| exe.fixed(r + 4 * k);
        Ok(Self {
            name: exe.text(r + 4 * 24)?,
            files: [exe.text(r)?.to_ascii_uppercase(), exe.text(r + 28)?.to_ascii_uppercase()],
            maps: [words(2)?, words(3)?, words(4)?],
            floor_map: words(10)?,
            // The third layer's value is the row at the top of a 224-line screen.
            ground: [fixed(15)?, fixed(16)?, fixed(17)? + 224.0],
            scale: fixed(18)?,
            origin: [fixed(19)?, fixed(20)?, fixed(21)?],
            pages: *PAGES.get(i).context("no such arena")?,
        })
    }
}

/// The 2048x512 layers, front to back.
fn layers(d: &[u8], maps: [usize; 3]) -> Result<Vec<RgbaImage>> {
    let colors = palette(d, 0x40, 512)?;
    let mut cells = vec![0u8; 4096 * 64];
    let mut o = 0x440;
    for i in 0..3 {
        let (base, count) = (word(d, 4 + 8 * i)?, word(d, 8 + 8 * i)?);
        ensure!(base <= 4096 && count <= 4096, "bad backdrop characters");
        let part = cells.get_mut(base * 64..(base + count) * 64).context("bad backdrop characters")?;
        part.copy_from_slice(&nibbles(at(d, o, count * 32)?));
        o += count * 32;
    }
    let mut out = vec![];
    for (i, map) in maps.into_iter().enumerate().filter(|m| m.1 != 0) {
        let (control, bank) = (word(d, 28 + 4 * i)?, word(d, 40 + 4 * i)?);
        let map = at(d, map, 0x8000)?;
        let mut im = RgbaImage::new(2048, 512);
        for (x, y, p) in im.enumerate_pixels_mut() {
            let (cx, cy) = (x as usize / 8, y as usize / 8);
            let e = u16(map, 2 * (cx / 64 * 4096 + cy * 64 + cx % 64))? as usize;
            let (mut px, mut py) = (x as usize % 8, y as usize % 8);
            // Two entry formats: 12-bit numbers, or 10-bit numbers with flips.
            let cell = if control & 0x4000 != 0 {
                e & 0xfff
            } else {
                px ^= if e & 0x400 != 0 { 7 } else { 0 };
                py ^= if e & 0x800 != 0 { 7 } else { 0 };
                (e & 0x3ff) + (control & 0x3fff) * 8
            };
            let v = cells.get(cell * 64 + py * 8 + px).copied().unwrap_or(0) as usize;
            if v != 0 {
                let [r, g, b] = colors.get(bank * 256 + (e >> 12) * 16 + v).copied().unwrap_or_default();
                *p = image::Rgba([r, g, b, 255]);
            }
        }
        out.push(im);
    }
    Ok(out)
}

/// One 512x512 page of the plane per map page.
fn page(d: &[u8], map: usize, n: usize, colors: &[[u8; 3]]) -> Result<RgbaImage> {
    let map = at(d, map + n * 0x1000, 0x1000)?;
    let mut im = RgbaImage::new(512, 512);
    for (x, y, p) in im.enumerate_pixels_mut() {
        let e = word(map, 4 * (y as usize / 16 * 32 + x as usize / 16))?;
        let px = (x as usize % 16) ^ if e & 1 << 30 != 0 { 15 } else { 0 };
        let py = (y as usize % 16) ^ if e & 1 << 31 != 0 { 15 } else { 0 };
        let o = 0x200 + (e & 0x7fff) * 32 + (py / 8 * 2 + px / 8) * 64 + py % 8 * 8 + px % 8;
        let [r, g, b] = colors.get(u8(d, o)? as usize).copied().unwrap_or_default();
        *p = image::Rgba([r, g, b, 255]);
    }
    Ok(im)
}

const STEPS: usize = 96;

pub struct Arena {
    pub glb: Vec<u8>,
    /// Name and PNG.
    pub images: Vec<(String, Vec<u8>)>,
}

pub fn convert(s: &Stage, i: usize, back: &[u8], floor: &[u8]) -> Result<Arena> {
    let colors = palette(floor, 0, 256)?;
    let layers = layers(back, s.maps)?;
    let mut images = vec![];
    let mut g = Glb::default();
    g.nodes.push(json!({"name":s.name,"scale":[SCALE, SCALE, SCALE]}));
    let ceiling = s.origin[1];
    // Rooms: the wall's own height in pixels has to reach the ceiling plane.
    // shortcut: distances are chosen for the view; the game scrolls the layers and has no depth for them.
    let radius = match i {
        4 => ceiling / 190.0 * 2048.0 / TAU,
        8 => ceiling / 99.0 * 2048.0 / TAU,
        _ => 8000.0,
    };
    let ring = |r: f32, a: usize| {
        let t = a as f32 / STEPS as f32 * TAU;
        [r * libm::sinf(t), -r * libm::cosf(t)]
    };
    let far = radius * (1.0 + 0.06 * layers.len() as f32);
    let [floor_pages, ceiling_pages] = s.pages;
    for (name, rows, y) in [("floor", floor_pages, 0.0), ("ceiling", ceiling_pages, ceiling)] {
        let Some(first) = rows.first() else { continue };
        let mut im = RgbaImage::new(512 * first.len() as u32, 512 * rows.len() as u32);
        for (r, row) in rows.iter().enumerate() {
            for (c, n) in row.iter().enumerate() {
                image::imageops::replace(
                    &mut im,
                    &page(floor, s.floor_map, *n, &colors)?,
                    512 * c as i64,
                    512 * r as i64,
                );
            }
        }
        let png = pixels::png(&im)?;
        let uv = |p: [f32; 2]| {
            [(p[0] - s.origin[0]) / s.scale / im.width() as f32, (p[1] - s.origin[2]) / s.scale / im.height() as f32]
        };
        let mut m = Mesh::default();
        for a in 0..STEPS {
            // Seen from inside the room.
            let (p, q) = if y == 0.0 { (ring(far, a + 1), ring(far, a)) } else { (ring(far, a), ring(far, a + 1)) };
            for v in [[0.0, 0.0], p, q] {
                m.pos.push([v[0], y, v[1]]);
                m.uv.push(uv(v));
            }
        }
        add(&mut g, name, &png, REPEAT, &m);
        images.push((name.to_string(), png));
    }
    for (k, (im, ground)) in layers.iter().zip(s.ground).enumerate() {
        // The subway wall curves below the common ground row.
        let bottom = if i == 4 && k == 1 { 397.0 } else { ground.min(512.0) };
        let r = radius * (1.0 + 0.06 * k as f32);
        let top = bottom * r * TAU / 2048.0;
        let mut m = Mesh::default();
        for a in 0..STEPS {
            let (p, q) = (ring(r, a), ring(r, a + 1));
            let (u, v) = (a as f32 / STEPS as f32, (a + 1) as f32 / STEPS as f32);
            let t = bottom / 512.0;
            let (a, b) = ((p, 0.0, u, t), (q, 0.0, v, t));
            let (c, d) = ((q, top, v, 0.0), (p, top, u, 0.0));
            for (p, y, u, v) in [a, b, c, a, c, d] {
                m.pos.push([p[0], y, p[1]]);
                m.uv.push([u, v]);
            }
        }
        let name = format!("backdrop_{}", k + 1);
        let png = pixels::png(im)?;
        add(&mut g, &name, &png, CLAMP, &m);
        images.push((name, png));
    }
    let children: Vec<_> = (1..g.nodes.len()).collect();
    g.set_node(0, "children", json!(children));
    Ok(Arena { glb: g.finish()?, images })
}

fn add(g: &mut Glb, name: &str, png: &[u8], wrap: u32, m: &Mesh) {
    let material = g.material(name, png.to_vec(), wrap, true);
    let mesh = g.mesh(name, &[(material, m)]);
    g.nodes.push(json!({"name":name,"mesh":mesh}));
}
