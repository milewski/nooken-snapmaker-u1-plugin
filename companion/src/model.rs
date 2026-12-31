//! On-demand, read-only preview of the selected job. Neither the source file nor
//! the mesh is written to disk. Keep at most one reconstruction in flight.
mod gcode;
mod surface;
#[cfg(test)]
mod tests;

use crate::{State, illustration, printer};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub(super) fn supported(file: &str) -> bool {
    file.rsplit_once('.')
        .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("gcode"))
}

#[derive(PartialEq, Clone)]
struct Job {
    host: String,
    file: String,
    id: String,
    generation: u64,
    colors: [[u8; 3]; gcode::LOGICAL_TOOLS],
}

pub(super) struct Preview {
    pub key: String,
    pub bounds: Option<[[f32; 3]; 2]>,
}

struct Rendered {
    bytes: Vec<u8>,
    bounds: [[f32; 3]; 2],
}

impl Job {
    fn current(state: &State) -> Option<Self> {
        let reading = state.reading.as_ref()?.as_ref().ok()?;
        let host = state.preferences.selected.clone()?;
        let file = reading["source"].as_str()?;
        if !supported(file) {
            return None;
        }
        let colors = std::array::from_fn(|tool| {
            let slot = reading["filament"]["extruder_map_table"][tool]
                .as_u64()
                .filter(|&n| n < 4)
                .map(|n| n as usize)
                .or_else(|| (tool < 4).then_some(tool));
            let reported = slot.and_then(|slot| {
                let filament = &reading["filament"];
                let has_material = filament["filament_exist"][slot] == true
                    && filament["filament_type"][slot]
                        .as_str()
                        .is_some_and(|name| !name.is_empty() && !name.eq_ignore_ascii_case("NONE"));
                illustration::physical_colors(reading, slot, has_material)
                    .into_iter()
                    .next()
            });
            let hex = reported
                .or_else(|| {
                    illustration::slot(&reading["model"]["colours"], tool)
                        .and_then(illustration::rgb)
                })
                .unwrap_or_else(|| "#9585D9".into());
            std::array::from_fn(|i| u8::from_str_radix(&hex[1 + i * 2..3 + i * 2], 16).unwrap())
        });
        Some(Self {
            host,
            file: file.to_owned(),
            id: reading["job"].as_str()?.to_owned(),
            generation: state.generation,
            colors,
        })
    }

    fn key(&self) -> String {
        let mut hash = blake3::Hasher::new();
        for field in [&self.host, &self.file, &self.id] {
            hash.update(&(field.len() as u64).to_le_bytes());
            hash.update(field.as_bytes());
        }
        hash.update(&self.generation.to_le_bytes());
        hash.update(self.colors.as_flattened());
        hash.finalize().to_hex().to_string()
    }

    fn render(&self) -> Option<Rendered> {
        let raw = printer::gcode(&self.host, &self.file)?;
        let path = gcode::parse(&raw)?;
        drop(raw);
        let mesh = surface::build(&path)?;
        Some(Rendered {
            bytes: encode(&mesh, &self.colors)?,
            bounds: mesh.print_bounds,
        })
    }
}

enum Entry {
    Pending,
    Ready(Job, Rendered),
    Failed(Job, Instant),
}

#[derive(Default)]
pub(super) struct Cache(Arc<Mutex<Option<Entry>>>);

impl Cache {
    pub(super) fn preview(&self, state: &State) -> Option<Preview> {
        let job = Job::current(state)?;
        let cache = self.0.lock().unwrap();
        let bounds = match cache.as_ref() {
            Some(Entry::Ready(key, model)) if key == &job => Some(model.bounds),
            Some(Entry::Failed(key, _)) if key == &job => return None,
            _ => None,
        };
        Some(Preview {
            key: job.key(),
            bounds,
        })
    }

    pub fn response(&self, state: &State) -> (u16, &'static str, Vec<u8>) {
        const TYPE: &str = "model/gltf-binary";
        let Some(job) = Job::current(state) else {
            return (404, TYPE, vec![]);
        };
        let mut cache = self.0.lock().unwrap();
        match cache.as_ref() {
            Some(Entry::Pending) => return (202, TYPE, vec![]),
            Some(Entry::Ready(key, model)) if key == &job => {
                return (200, TYPE, model.bytes.clone());
            }
            Some(Entry::Failed(key, at))
                if key == &job && at.elapsed() < Duration::from_secs(30) =>
            {
                return (404, TYPE, vec![]);
            }
            _ => {}
        }
        *cache = Some(Entry::Pending);
        let shared = self.0.clone();
        std::thread::spawn(move || {
            let result = match job.render() {
                Some(model) => Entry::Ready(job, model),
                None => Entry::Failed(job, Instant::now()),
            };
            *shared.lock().unwrap() = Some(result);
        });
        (202, TYPE, vec![])
    }
}

// One embedded buffer. Split the index stream to stay below 90,000 elements
// per accessor, remapping the vertices shared between neighbouring chunks.
fn encode(mesh: &surface::Mesh, palette: &[[u8; 3]; gcode::LOGICAL_TOOLS]) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    let mut views = Vec::new();
    let mut accessors = Vec::new();
    let mut primitives = Vec::new();
    let mut total = 0;
    for faces in mesh.triangles.chunks(30000) {
        let mut ids = vec![u32::MAX; mesh.positions.len()];
        let mut original = Vec::new();
        let start = data.len();
        for &vertex in faces.iter().flatten() {
            let id = &mut ids[vertex as usize];
            if *id == u32::MAX {
                *id = original.len() as u32;
                original.push(vertex as usize);
            }
            data.extend(id.to_le_bytes());
        }
        total += original.len();
        if total > 90000 {
            return None;
        }
        let index = accessors.len();
        views.push(
            json!({"buffer":0,"byteOffset":start,"byteLength":data.len()-start,"target":34963}),
        );
        accessors.push(json!({"bufferView":views.len()-1,"componentType":5125,"type":"SCALAR","count":faces.len()*3}));
        for attribute in 0..3 {
            let offset = data.len();
            let mut min = [f32::INFINITY; 3];
            let mut max = [f32::NEG_INFINITY; 3];
            for &i in &original {
                let point = match attribute {
                    0 => mesh.positions[i],
                    1 => mesh.normals[i],
                    _ => palette[mesh.tools[i] as usize].map(srgb_to_linear),
                };
                for (j, v) in point.into_iter().enumerate() {
                    min[j] = min[j].min(v);
                    max[j] = max[j].max(v);
                    data.extend(v.to_le_bytes());
                }
            }
            views.push(json!({"buffer":0,"byteOffset":offset,"byteLength":data.len()-offset,"target":34962}));
            accessors.push(
                json!({"bufferView":views.len()-1,"componentType":5126,"type":"VEC3",
                "count":original.len(),"min":min,"max":max}),
            );
        }
        primitives.push(json!({"indices": index,"material":0,
            "attributes":{"POSITION":index+1,"NORMAL":index+2,"COLOR_0":index+3}}));
    }
    let scene: Value = json!({"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],
        "nodes":[{"mesh":0}],"meshes":[{"primitives":primitives}],
        "materials":[{"pbrMetallicRoughness":{"metallicFactor":0,"roughnessFactor":0.68}}],
        "buffers":[{"byteLength":data.len()}],"bufferViews":views,"accessors":accessors});
    let mut json = serde_json::to_vec(&scene).ok()?;
    json.resize(json.len().next_multiple_of(4), b' ');
    let len = 28 + json.len() + data.len();
    let mut bytes = Vec::with_capacity(len);
    bytes.extend(b"glTF");
    bytes.extend(2u32.to_le_bytes());
    bytes.extend((len as u32).to_le_bytes());
    bytes.extend((json.len() as u32).to_le_bytes());
    bytes.extend(b"JSON");
    bytes.extend(json);
    bytes.extend((data.len() as u32).to_le_bytes());
    bytes.extend(b"BIN\0");
    bytes.extend(data);
    Some(bytes)
}

fn srgb_to_linear(channel: u8) -> f32 {
    let value = f32::from(channel) / 255.;
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}
