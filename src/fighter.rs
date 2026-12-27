//! Fighters: SGL polygon objects on a skeleton, one skinned GLB per costume with every motion.
use crate::{bytes::*, exe::Exe, glb::*, motion::Motion, pixels};
use anyhow::{Context, Result, ensure};
use image::RgbaImage;
use serde_json::{Value, json};
use std::collections::HashMap;

pub struct Fighter {
    pub code: &'static str,
    pub name: &'static str,
    pub weapon: &'static str,
    /// Its joints' records in the program.
    skeleton: usize,
}
/// In the game's order (`F1`..`F9`).
pub const FIGHTERS: [Fighter; 9] = [
    Fighter { code: "TON", name: "Yoko Kono", weapon: "Tonfa", skeleton: 0x6062e68 },
    Fighter { code: "NUN", name: "Joe Inagaki", weapon: "Nunchaku", skeleton: 0x60631c8 },
    Fighter { code: "SAI", name: "Nagi Hojo", weapon: "Sai", skeleton: 0x6063568 },
    Fighter { code: "BOK", name: "Hiroshi Kurosawa", weapon: "Bokken", skeleton: 0x60638c8 },
    Fighter { code: "SSK", name: "Yusaku Kudo", weapon: "Three-section staff", skeleton: 0x6063c48 },
    Fighter { code: "KON", name: "Toru \"Tommy\" Kiriu", weapon: "Bo", skeleton: 0x6063fe8 },
    Fighter { code: "KAN", name: "Lisa Kusanami", weapon: "Double sticks", skeleton: 0x6064368 },
    Fighter { code: "HAM", name: "Saburo Zaimoku", weapon: "Hammer", skeleton: 0x60646c8 },
    Fighter { code: "BOS", name: "Red Eye", weapon: "Tonfa", skeleton: 0x60649e8 },
];
pub const MODELS: [&str; 3] = ["Costume 1", "Costume 2", "Metal"];
const FILES: usize = 0x6053d5c;
/// Game units to meters: the fighters stand about 440 units tall.
pub const SCALE: f32 = 0.004;

/// The disc file of model `v` (0, 1: costumes, 2: the gray metal model) and its tables: textures, pictures, palettes.
pub fn file(exe: &Exe, fighter: usize, v: usize) -> Result<(String, [usize; 3])> {
    let r = FILES + 28 * (3 * fighter + v);
    Ok((exe.text(r)?.to_ascii_uppercase(), [exe.word(r + 8)?, exe.word(r + 12)?, exe.word(r + 16)?]))
}

struct Joint {
    parent: usize,
    offset: [f32; 3],
    /// Hinges turn on Z only.
    hinge: bool,
    /// The polygon objects drawn at rest.
    parts: Vec<usize>,
}

fn skeleton(exe: &Exe, who: &Fighter, v: usize) -> Result<Vec<Joint>> {
    let mut joints: Vec<Joint> = vec![];
    let mut last: Option<Vec<u8>> = None;
    let mut faces = vec![];
    for i in 0..40 {
        let a = who.skeleton + 32 * i;
        if exe.word(a)? == 0 {
            return Ok(joints);
        }
        let r: [u8; 32] = array(&exe.0, Exe::o(a))?;
        let (kind, parent, detail) = (r[28], r[29] as usize, r[31]);
        // Records at one parent and offset are alternatives for the same joint.
        let place = r[16..28].to_vec();
        let first = last.replace(place.clone()) != Some(place) || joints.last().is_some_and(|j| j.parent != parent);
        if first {
            ensure!(parent <= joints.len() && (kind == 2 || kind == 3), "bad joint at {a:#x}");
            joints.push(Joint {
                parent,
                offset: [fixed(&r, 16)?, fixed(&r, 20)?, fixed(&r, 24)?],
                hinge: kind == 2,
                parts: vec![],
            });
        }
        let head = joints.len() == 2;
        let Some(joint) = joints.last_mut() else {
            continue;
        };
        // 1: costumes only, 2: metal model only.
        if (v < 2 && detail == 2) || (v == 2 && detail == 1) {
            continue;
        }
        let object = word(&r, 4 * v)?;
        if joint.parts.is_empty() {
            joint.parts.push(object);
        } else if head && v < 2 {
            // The head has no front: a face is drawn over it. Red Eye's mask is a face and a smaller piece.
            // shortcut: only the resting face is exported, not the expressions; add them when the switch table is known.
            let small = who.code == "BOS" && i >= 5;
            if !faces.contains(&small) {
                faces.push(small);
                joint.parts.push(object);
            }
        }
    }
    anyhow::bail!("the skeleton of {} has no end", who.name)
}

/// What a polygon shows: a texture with a palette, or one color.
#[derive(PartialEq, Eq, Hash, Clone, Copy)]
enum Skin {
    Texture { number: usize, palette: usize, clear: bool },
    Color(usize),
}

struct Model<'a> {
    d: &'a [u8],
    tables: [usize; 3],
    tiles: Vec<RgbaImage>,
    known: HashMap<Skin, usize>,
    /// Every vertex transformed so far and its joint. Objects may stitch to vertices of the ones drawn before them.
    points: Vec<([f32; 3], u8)>,
}

struct Quad {
    /// In the bind pose: joints unrotated.
    corners: [[f32; 3]; 4],
    joints: [u8; 4],
    tile: usize,
    flip: [bool; 2],
    double: bool,
}

impl Model<'_> {
    fn tile(&mut self, skin: Skin) -> Result<usize> {
        if let Some(t) = self.known.get(&skin) {
            return Ok(*t);
        }
        let [textures, pictures, palettes] = self.tables;
        let tile = match skin {
            Skin::Color(c) => {
                let [r, g, b] = rgb(u16(self.d, palettes + 2 * c)?);
                RgbaImage::from_pixel(1, 1, image::Rgba([r, g, b, 255]))
            }
            Skin::Texture { number, palette: p, clear } => {
                let (w, h) = (u16(self.d, textures + 8 * number)?, u16(self.d, textures + 8 * number + 2)?);
                let (w, h) = (w as usize, h as usize);
                ensure!(w > 0 && h > 0 && w <= 504 && h <= 255, "texture {number} is {w}x{h}");
                ensure!(u16(self.d, pictures + 8 * number)? as usize == number, "picture list is out of order");
                let pixels = nibbles(at(self.d, word(self.d, pictures + 8 * number + 4)?, w * h / 2)?);
                pixels::indexed(w, h, &pixels, &palette(self.d, palettes + 2 * p, 16)?, clear)?
            }
        };
        self.tiles.push(tile);
        self.known.insert(skin, self.tiles.len() - 1);
        Ok(self.tiles.len() - 1)
    }

    /// An SGL PDATA object of joint `joint`, which rests at `bind`.
    fn object(&mut self, o: usize, joint: u8, bind: [f32; 3]) -> Result<Vec<Quad>> {
        let d = self.d;
        let [points, npoints, polygons, npolygons, attributes] = {
            let mut h = [0; 5];
            for (i, h) in h.iter_mut().enumerate() {
                *h = word(d, o + 4 * i)?;
            }
            h
        };
        ensure!(npoints < 4000 && npolygons < 4000, "bad object at {o:#x}");
        let first = self.points.len();
        for i in 0..npoints {
            let p = points + 12 * i;
            self.points.push(([fixed(d, p)? + bind[0], fixed(d, p + 4)? + bind[1], fixed(d, p + 8)? + bind[2]], joint));
        }
        let mut out = vec![];
        for i in 0..npolygons {
            let (p, a) = (polygons + 20 * i, attributes + 12 * i);
            let mut corners = [([0.0; 3], 0); 4];
            for (k, c) in corners.iter_mut().enumerate() {
                let n = isize::from(i16(d, p + 12 + 2 * k)?);
                let point = first.checked_add_signed(n).and_then(|n| self.points.get(n));
                *c = *point.with_context(|| format!("bad vertex in object {o:#x}"))?;
            }
            let (mode, color, dir) = (u16(d, a + 4)?, u16(d, a + 6)? as usize & 0x7ff, u16(d, a + 10)?);
            let skin = if dir & 2 != 0 {
                Skin::Texture { number: u16(d, a + 2)? as usize, palette: color, clear: mode & 0x40 == 0 }
            } else {
                Skin::Color(color)
            };
            out.push(Quad {
                corners: corners.map(|c| c.0),
                joints: corners.map(|c| c.1),
                tile: self.tile(skin)?,
                flip: [dir & 0x10 != 0, dir & 0x20 != 0],
                double: u8(d, a)? != 0,
            });
        }
        Ok(out)
    }
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    zip(a, b, |a, b| a - b)
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The Saturn stretches a sprite over the four corners, so quads that are not parallelograms are split finer
/// to keep the picture straight on triangle hardware.
fn triangles(q: &Quad, uv: impl Fn(f32, f32) -> [f32; 2], out: &mut Mesh) {
    let [a, b, c, d] = q.corners;
    let bend = sub(sub(c, b), sub(d, a));
    let size = dot(sub(c, a), sub(c, a)).max(dot(sub(d, b), sub(d, b)));
    let stitch = q.joints.iter().any(|j| *j != q.joints[0]);
    let n = if stitch || dot(bend, bend) < size * 0.0004 { 1 } else { 4 };
    let point = |i: usize, j: usize| {
        let (s, t) = (i as f32 / n as f32, j as f32 / n as f32);
        let mix = |a, b, t: f32| zip(a, b, |a, b| a * (1.0 - t) + b * t);
        let p = mix(mix(a, b, s), mix(d, c, s), t);
        let (s, t) = (if q.flip[0] { 1.0 - s } else { s }, if q.flip[1] { 1.0 - t } else { t });
        let [ja, jb, jc, jd] = q.joints;
        let joint = match (n, i, j) {
            (1, 1, 0) => jb,
            (1, 1, 1) => jc,
            (1, 0, 1) => jd,
            _ => ja,
        };
        (p, uv(s, t), joint)
    };
    for j in 0..n {
        for i in 0..n {
            let [p, q, r, s] = [point(i, j), point(i + 1, j), point(i + 1, j + 1), point(i, j + 1)];
            for t in [[p, q, r], [p, r, s]] {
                let area = cross(sub(t[1].0, t[0].0), sub(t[2].0, t[0].0));
                if stitch || dot(area, area) > 1e-6 {
                    out.pos.extend(t.map(|v| v.0));
                    out.uv.extend(t.map(|v| v.1));
                    out.joint.extend(t.map(|v| v.2));
                }
            }
        }
    }
}

type Quat = [f32; 4];
fn mul(a: Quat, b: Quat) -> Quat {
    let ([ax, ay, az, aw], [bx, by, bz, bw]) = (a, b);
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}
fn turn(axis: usize, angle: i16) -> Quat {
    let half = f32::from(angle) * std::f32::consts::PI / 65536.0;
    let (s, c) = (libm::sinf(half), libm::cosf(half));
    match axis {
        0 => [s, 0.0, 0.0, c],
        1 => [0.0, s, 0.0, c],
        _ => [0.0, 0.0, s, c],
    }
}

/// A track's value at frame `i`: its only one when constant.
fn key<T: Copy + Default>(track: &[T], i: usize) -> T {
    track.get(i).or(track.first()).copied().unwrap_or_default()
}

/// One joint's rotation keys. The root applies X, Z, Y, the other joints X, Y, Z.
fn rotations(tracks: &[Vec<i16>], root: bool) -> Vec<Quat> {
    let n = tracks.iter().map(Vec::len).max().unwrap_or(1);
    let mut keys: Vec<Quat> = Vec::with_capacity(n);
    for i in 0..n {
        let angle = |k: usize| tracks.get(k).map_or(0, |t| key(t, i));
        let mut q = match tracks.len() {
            1 => turn(2, angle(0)),
            _ if root => mul(turn(1, angle(1)), mul(turn(2, angle(2)), turn(0, angle(0)))),
            _ => mul(turn(2, angle(2)), mul(turn(1, angle(1)), turn(0, angle(0)))),
        };
        if keys.last().is_some_and(|p| p.iter().zip(&q).map(|(a, b)| a * b).sum::<f32>() < 0.0) {
            q = q.map(|v| -v);
        }
        keys.push(q);
    }
    keys
}

pub struct Clip {
    pub name: String,
    pub motion: Motion,
}

/// The costume as GLB, its texture sheet and what the gallery lists about it.
pub fn convert(
    exe: &Exe,
    who: &Fighter,
    v: usize,
    data: &[u8],
    tables: [usize; 3],
    clips: &[&Clip],
) -> Result<(Vec<u8>, Vec<u8>, Value)> {
    let costume = *MODELS.get(v).context("no such model")?;
    let joints = skeleton(exe, who, v)?;
    ensure!(joints.len() >= JOINTS.len(), "the skeleton of {} is not whole", who.name);
    let mut bind = vec![[0.0; 3]];
    for j in &joints {
        let parent = *bind.get(j.parent).context("a joint comes before its parent")?;
        bind.push(zip(parent, j.offset, |a, b| a + b));
    }
    let mut model = Model { d: data, tables, tiles: vec![], known: HashMap::new(), points: vec![] };
    let mut quads = vec![];
    // The game draws the pelvis, the chest and the thighs first. Their stitches count back through the vertices.
    let trunk = [8, 0, 9, 12];
    let mut order: Vec<_> = joints.iter().zip(bind.iter().skip(1)).enumerate().collect();
    order.sort_by_key(|(n, _)| trunk.iter().position(|t| t == n).unwrap_or(trunk.len()));
    for (n, (joint, rest)) in order {
        for o in &joint.parts {
            let object = model.object(*o, n as u8, *rest);
            quads.extend(object.with_context(|| format!("{} {costume}", who.name))?);
        }
    }
    let (sheet, places) = pixels::atlas(&model.tiles);
    let png = pixels::png(&sheet)?;
    let mut g = Glb::default();
    let single = g.material(who.code, png.clone(), CLAMP, false);
    let double = g.double_sided(single);
    let (mut front, mut both) = (Mesh::default(), Mesh::default());
    for q in &quads {
        let (&[x, y], tile) = places.get(q.tile).zip(model.tiles.get(q.tile)).context("a picture is missing")?;
        let (w, h) = (tile.width() as f32, tile.height() as f32);
        let uv =
            |s: f32, t: f32| [(x as f32 + s * w) / sheet.width() as f32, (y as f32 + t * h) / sheet.height() as f32];
        triangles(q, uv, if q.double { &mut both } else { &mut front });
    }

    // Node 0 scales to meters, node 1 is the root, node 1 + n is joint n.
    g.nodes.push(json!({"name":who.name,"scale":[SCALE, SCALE, SCALE],"children":[1]}));
    g.nodes.push(json!({"name":"root"}));
    for (i, j) in joints.iter().enumerate() {
        let name = JOINTS.get(i).copied().map_or_else(|| format!("weapon_{}", i + 1 - JOINTS.len()), Into::into);
        g.nodes.push(json!({"name":name,"translation":j.offset}));
    }
    for n in 0..=joints.len() {
        let children: Vec<_> = (2..).zip(&joints).filter(|(_, j)| j.parent == n).map(|(i, _)| i).collect();
        if !children.is_empty() {
            g.set_node(n + 1, "children", json!(children));
        }
    }
    let mesh = g.mesh(who.name, &[(single, &front), (double, &both)]);
    let nodes: Vec<_> = (2..joints.len() + 2).collect();
    let skin = g.skin(&nodes, bind.get(1..).unwrap_or_default());
    g.nodes.push(json!({"name":format!("{} mesh", who.name),"mesh":mesh,"skin":skin}));

    let channels = 3 + joints.iter().map(|j| if j.hinge { 1 } else { 3 }).sum::<usize>();
    let mut list = vec![];
    for clip in clips {
        let m = &clip.motion;
        let mut samplers = vec![];
        let mut targets = vec![];
        let mut add = |g: &mut Glb, node: usize, path: &str, output: usize, keys: usize| {
            samplers.push(json!({"input":g.times(keys),"output":output,"interpolation":"LINEAR"}));
            targets.push(json!({"sampler":samplers.len() - 1,"target":{"node":node,"path":path}}));
        };
        // Banks also hold the partner's half of a scene, whose weapon joints differ. The body matches everywhere.
        let own = m.rot.len() == channels;
        for (tracks, node) in m.pos.chunks(3).zip([1, joints.len() + 1]) {
            if node > 1 && !own {
                break;
            }
            let [x, y, z] = tracks else { break };
            let n = tracks.iter().map(Vec::len).max().unwrap_or(1);
            let keys: Vec<_> = (0..n).map(|i| [x, y, z].map(|t| key(t, i) as f32 / 65536.0)).collect();
            if list.is_empty() {
                g.set_node(node, "translation", json!(keys.first()));
            }
            let out = g.floats(&keys);
            add(&mut g, node, "translation", out, n);
        }
        let mut c = 0;
        for node in 1..=joints.len() + 1 {
            let n = if joints.get(node.wrapping_sub(2)).is_some_and(|j| j.hinge) { 1 } else { 3 };
            let Some(tracks) = m.rot.get(c..c + n).filter(|_| own || node <= JOINTS.len() + 1) else {
                break;
            };
            c += n;
            let keys = rotations(tracks, node == 1);
            // Viewers that do not animate show the first motion's stance.
            if list.is_empty() {
                g.set_node(node, "rotation", json!(keys.first()));
            }
            let bytes = keys.iter().flatten().flat_map(|v| ((v * 32767.0).round() as i16).to_le_bytes()).collect();
            let out = g.accessor(bytes, keys.len(), "VEC4", SHORT);
            add(&mut g, node, "rotation", out, keys.len());
        }
        g.animations.push(json!({"name":clip.name,"samplers":samplers,"channels":targets}));
        list.push(json!([clip.name, m.frames]));
    }
    let info = json!({"name":costume,"polygons":quads.len(),"textures":model.tiles.len(),"clips":list});
    Ok((g.finish()?, png, info))
}

const JOINTS: [&str; 15] = [
    "chest",
    "head",
    "shoulder_r",
    "elbow_r",
    "hand_r",
    "shoulder_l",
    "elbow_l",
    "hand_l",
    "pelvis",
    "hip_r",
    "knee_r",
    "foot_r",
    "hip_l",
    "knee_l",
    "foot_l",
];

#[cfg(test)]
#[allow(clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn joint_rotation_order() {
        // X by 90 degrees then Z by 90 degrees takes Y to Z and leaves it there.
        let q = rotations(&[vec![0x4000], vec![0], vec![0x4000]], false)[0];
        let rotate = |q: Quat, v: [f32; 3]| {
            let r = mul(mul(q, [v[0], v[1], v[2], 0.0]), [-q[0], -q[1], -q[2], q[3]]);
            [r[0].round(), r[1].round(), r[2].round()]
        };
        assert_eq!(rotate(q, [0.0, 1.0, 0.0]), [0.0, 0.0, 1.0]);
        assert_eq!(rotate(q, [1.0, 0.0, 0.0]), [0.0, 1.0, 0.0]);
    }

    #[test]
    fn uneven_quads_are_split() {
        let quad = |x: f32| Quad {
            corners: [[0.0; 3], [8.0, 0.0, 0.0], [x, 8.0, 0.0], [0.0, 8.0, 0.0]],
            joints: [0; 4],
            tile: 0,
            flip: [true, false],
            double: false,
        };
        let count = |x| {
            let mut m = Mesh::default();
            triangles(&quad(x), |s, t| [s, t], &mut m);
            assert_eq!(m.uv[0], [1.0, 0.0]);
            m.pos.len() / 3
        };
        assert_eq!((count(8.0), count(4.0), count(0.0)), (2, 32, 28));
    }
}
