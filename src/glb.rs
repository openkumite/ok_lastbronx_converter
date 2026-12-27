//! A small binary glTF 2.0 writer.
use anyhow::Result;
use serde_json::{Value, json};
use std::collections::HashMap;

pub const FLOAT: u32 = 5126;
pub const SHORT: u32 = 5122;
const BYTE: u32 = 5121;
pub const NEAREST: u32 = 9728;
pub const REPEAT: u32 = 10497;
pub const CLAMP: u32 = 33071;

#[derive(Default)]
pub struct Glb {
    bin: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
    images: Vec<Value>,
    materials: Vec<Value>,
    meshes: Vec<Value>,
    pub nodes: Vec<Value>,
    skins: Vec<Value>,
    pub animations: Vec<Value>,
    times: HashMap<usize, usize>,
}

/// `f` of each pair of coordinates.
pub fn zip([ax, ay, az]: [f32; 3], [bx, by, bz]: [f32; 3], f: impl Fn(f32, f32) -> f32) -> [f32; 3] {
    [f(ax, bx), f(ay, by), f(az, bz)]
}

/// Triangles, one vertex per corner.
#[derive(Default)]
pub struct Mesh {
    pub pos: Vec<[f32; 3]>,
    pub uv: Vec<[f32; 2]>,
    /// The joint each vertex follows, for skinned meshes.
    pub joint: Vec<u8>,
}

/// Sets a field of a JSON object.
fn set(object: Option<&mut Value>, key: &str, value: Value) {
    if let Some(Value::Object(o)) = object {
        o.insert(key.into(), value);
    }
}

impl Glb {
    pub fn set_node(&mut self, node: usize, key: &str, value: Value) {
        set(self.nodes.get_mut(node), key, value);
    }

    fn view(&mut self, bytes: impl IntoIterator<Item = u8>) -> usize {
        self.bin.resize(self.bin.len().next_multiple_of(4), 0);
        let start = self.bin.len();
        self.bin.extend(bytes);
        self.views.push(json!({"buffer":0,"byteOffset":start,"byteLength":self.bin.len() - start}));
        self.views.len() - 1
    }

    pub fn accessor(&mut self, bytes: Vec<u8>, count: usize, kind: &str, component: u32) -> usize {
        let view = self.view(bytes);
        self.accessors.push(json!({"bufferView":view,"componentType":component,"count":count,"type":kind}));
        let a = self.accessors.len() - 1;
        if component == SHORT {
            set(self.accessors.get_mut(a), "normalized", json!(true));
        }
        a
    }

    pub fn floats<const N: usize>(&mut self, v: &[[f32; N]]) -> usize {
        let bytes = v.iter().flatten().flat_map(|f| f.to_le_bytes()).collect();
        self.accessor(bytes, v.len(), if N == 2 { "VEC2" } else { "VEC3" }, FLOAT)
    }

    /// Frame times at 60 per second, shared by every track of the same length.
    pub fn times(&mut self, frames: usize) -> usize {
        if let Some(a) = self.times.get(&frames) {
            return *a;
        }
        let bytes = (0..frames).flat_map(|i| (i as f32 / 60.0).to_le_bytes()).collect();
        let a = self.accessor(bytes, frames, "SCALAR", FLOAT);
        set(self.accessors.get_mut(a), "min", json!([0.0]));
        set(self.accessors.get_mut(a), "max", json!([(frames - 1) as f32 / 60.0]));
        self.times.insert(frames, a);
        a
    }

    /// An unlit, pixel-exact, cut-out material. The Saturn textures carry their own shading.
    pub fn material(&mut self, name: &str, png: Vec<u8>, wrap: u32, double: bool) -> usize {
        let view = self.view(png);
        self.images.push(json!({"name":name,"bufferView":view,"mimeType":"image/png","_wrap":wrap}));
        self.materials.push(json!({
            "name":name,"doubleSided":double,"alphaMode":"MASK","alphaCutoff":0.5,
            "extensions":{"KHR_materials_unlit":{}},
            "pbrMetallicRoughness":{"baseColorTexture":{"index":self.images.len() - 1},"metallicFactor":0.0,"roughnessFactor":1.0}
        }));
        self.materials.len() - 1
    }

    /// The same texture on another material, for polygons with other culling.
    pub fn double_sided(&mut self, material: usize) -> usize {
        self.materials.extend(self.materials.get(material).cloned());
        let copy = self.materials.len() - 1;
        set(self.materials.get_mut(copy), "doubleSided", json!(true));
        copy
    }

    pub fn mesh(&mut self, name: &str, parts: &[(usize, &Mesh)]) -> usize {
        let mut primitives = vec![];
        for (material, m) in parts.iter().filter(|p| !p.1.pos.is_empty()) {
            let p = self.floats(&m.pos);
            let bound =
                |pick: fn(f32, f32) -> f32| m.pos.iter().copied().reduce(|a, b| zip(a, b, pick)).unwrap_or_default();
            set(self.accessors.get_mut(p), "min", json!(bound(f32::min)));
            set(self.accessors.get_mut(p), "max", json!(bound(f32::max)));
            let uv = self.floats(&m.uv);
            let mut attributes = json!({"POSITION":p,"TEXCOORD_0":uv});
            if !m.joint.is_empty() {
                let four = |f: &dyn Fn(u8) -> u8| m.joint.iter().flat_map(|j| [f(*j), 0, 0, 0]).collect::<Vec<_>>();
                set(Some(&mut attributes), "JOINTS_0", json!(self.accessor(four(&|j| j), m.joint.len(), "VEC4", BYTE)));
                let weights = self.accessor(four(&|_| 255), m.joint.len(), "VEC4", BYTE);
                set(self.accessors.get_mut(weights), "normalized", json!(true));
                set(Some(&mut attributes), "WEIGHTS_0", json!(weights));
            }
            primitives.push(json!({"attributes":attributes,"material":material}));
        }
        self.meshes.push(json!({"name":name,"primitives":primitives}));
        self.meshes.len() - 1
    }

    /// A skin whose joints rest unrotated at `bind`.
    pub fn skin(&mut self, joints: &[usize], bind: &[[f32; 3]]) -> usize {
        let matrices = bind.iter().flat_map(|b| {
            let [x, y, z] = b.map(|v| -v);
            [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, x, y, z, 1.0f32]
        });
        let a = self.accessor(matrices.flat_map(f32::to_le_bytes).collect(), bind.len(), "MAT4", FLOAT);
        self.skins.push(json!({"joints":joints,"inverseBindMatrices":a}));
        self.skins.len() - 1
    }

    pub fn finish(mut self) -> Result<Vec<u8>> {
        self.bin.resize(self.bin.len().next_multiple_of(4), 0);
        let mut samplers = vec![];
        let mut textures = vec![];
        for (i, image) in self.images.iter_mut().enumerate() {
            let wrap = image.as_object_mut().and_then(|o| o.remove("_wrap"));
            samplers.push(json!({"magFilter":NEAREST,"minFilter":NEAREST,"wrapS":wrap,"wrapT":wrap}));
            textures.push(json!({"source":i,"sampler":i}));
        }
        let children: Vec<_> = self
            .nodes
            .iter()
            .filter_map(|n| n.get("children")?.as_array())
            .flatten()
            .filter_map(Value::as_u64)
            .collect();
        let roots: Vec<_> = (0..self.nodes.len() as u64).filter(|n| !children.contains(n)).collect();
        let mut root = json!({
            "asset":{"version":"2.0","generator":"ok_lastbronx_converter"},
            "extensionsUsed":["KHR_materials_unlit"],
            "scene":0,"scenes":[{"nodes":roots}],
            "nodes":self.nodes,"meshes":self.meshes,"materials":self.materials,
            "textures":textures,"samplers":samplers,"images":self.images,
            "accessors":self.accessors,"bufferViews":self.views,
            "buffers":[{"byteLength":self.bin.len()}]
        });
        for (key, list) in [("animations", self.animations), ("skins", self.skins)] {
            if !list.is_empty() {
                set(Some(&mut root), key, json!(list));
            }
        }
        let mut text = serde_json::to_vec(&root)?;
        text.resize(text.len().next_multiple_of(4), b' ');
        let mut out = b"glTF\x02\0\0\0".to_vec();
        out.extend(((28 + text.len() + self.bin.len()) as u32).to_le_bytes());
        for (tag, chunk) in [(b"JSON", &text), (b"BIN\0", &self.bin)] {
            out.extend((chunk.len() as u32).to_le_bytes());
            out.extend(tag);
            out.extend(chunk);
        }
        Ok(out)
    }
}
