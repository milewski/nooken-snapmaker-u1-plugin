//! The printer is plugin artwork. Nooken only receives a still or a regular PNG grid.
use super::{ICON, State, TOOLS};
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ImageEncoder, Rgba, RgbaImage, imageops};
use serde::Serialize;
use serde_json::{Value, json};
use std::{f32::consts::TAU, path::PathBuf, sync::Mutex};

type Ink = Rgba<u8>;
const HUB: Ink = Rgba([23, 37, 56, 255]);
const FLANGE: Ink = Rgba([52, 62, 86, 255]);
const RIM: Ink = Rgba([223, 231, 244, 255]);
const UNKNOWN: Ink = Rgba([119, 128, 152, 255]);
const MINT: Ink = Rgba([92, 240, 189, 255]);
const GOLD: Ink = Rgba([255, 211, 97, 255]);
const ALERT: Ink = Rgba([254, 135, 88, 255]);
// Only the two near reels are visible from this angle. All four inlets
// remain visible on the top of the printer (360 × 432 artwork coordinates).
const MOUNTS: [(i32, i32); 2] = [(48, 220), (58, 324)];
const COLUMNS: u32 = 6;
const ROWS: u32 = 5;
const FRAMES: u32 = COLUMNS * ROWS;

pub(super) fn rgb(value: &str) -> Option<String> {
    let hex = value.trim().trim_start_matches('#');
    if !matches!(hex.len(), 6 | 8)
        || !hex.bytes().all(|b| b.is_ascii_hexdigit())
        || hex.ends_with("00") && hex.len() == 8
    {
        return None;
    }
    Some(format!("#{}", &hex[..6]))
}

pub(super) fn slot(data: &Value, index: usize) -> Option<&str> {
    if let Some(line) = data.as_str() {
        line.split(';').nth(index)
    } else {
        data[index].as_str()
    }
}

/// Some firmware reports plain white for an unconfigured inlet. Only use
/// slicer metadata if the tool mapping identifies one unambiguous material.
pub(super) fn colors(reading: &Value, index: usize, material: bool) -> Vec<String> {
    let config = &reading["filament"];
    if config["filament_exist"][index] == false {
        return Vec::new();
    }
    let colors = physical_colors(reading, index, material);
    if !colors.is_empty()
        || material
        || reading["head"]["extruder"] != TOOLS[index]
        || !matches!(reading["state"].as_str(), Some("printing" | "paused"))
    {
        return colors;
    }
    let captured = &reading["model"]["colours"];
    if let Some(mapping) = config["extruder_map_table"].as_array() {
        let mut matches = mapping
            .iter()
            .enumerate()
            .filter(|(_, tool)| tool.as_u64() == Some(index as u64))
            .filter_map(|(i, _)| slot(captured, i).and_then(rgb));
        let first = matches.next();
        return first
            .filter(|_| matches.next().is_none())
            .into_iter()
            .collect();
    }
    if config.as_object().is_none_or(|c| c.is_empty()) {
        return slot(captured, index).and_then(rgb).into_iter().collect();
    }
    Vec::new()
}

pub(super) fn physical_colors(reading: &Value, index: usize, material: bool) -> Vec<String> {
    let config = &reading["filament"];
    if config["filament_exist"][index] == false {
        return Vec::new();
    }
    let primary = config["filament_color_rgba"][index].as_str().and_then(rgb);
    let mut colors = Vec::new();
    if let Some(bands) = config["filament_color_multi"][index]["colors"].as_array() {
        for band in bands.iter().take(4) {
            if let Some(color) = band.as_str().and_then(rgb)
                && !colors
                    .iter()
                    .any(|c: &String| c.eq_ignore_ascii_case(&color))
            {
                colors.push(color);
            }
        }
    }
    // Snapmaker updates the primary value when a color is edited. On firmware
    // where the bands can lag, keep them only if their first color still agrees.
    if let Some(primary) = primary
        && !colors
            .first()
            .is_some_and(|band| band.eq_ignore_ascii_case(&primary))
    {
        colors.clear();
        if material || !primary.eq_ignore_ascii_case("#ffffff") {
            colors.push(primary);
        }
    }
    colors
}

#[derive(Serialize)]
struct Reel {
    empty: bool,
    #[serde(skip)]
    material: Option<String>,
    shades: Vec<[u8; 4]>,
}

#[derive(Serialize)]
pub(super) struct Diagram {
    reels: [Reel; 4],
    active: Option<usize>,
    spinning: bool,
    signal: [u8; 4],
    preview: Option<PathBuf>,
}

#[derive(Default)]
pub(super) struct Cache(Mutex<Option<(String, Vec<u8>)>>);

impl Diagram {
    pub(super) fn new(state: &State) -> Option<Self> {
        let reading = state.reading.as_ref()?.as_ref().ok()?;
        let snapshot = state.monitor();
        let reels = std::array::from_fn(|i| {
            let tool = &snapshot["tools"][i];
            let shades = tool["colors"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| {
                    let value = u32::from_str_radix(v.as_str()?.strip_prefix('#')?, 16).ok()?;
                    Some(((value << 8) | 255).to_be_bytes())
                })
                .collect();
            Reel {
                empty: tool["loaded"] == false,
                material: tool["material"].as_str().map(String::from),
                shades,
            }
        });
        let status = reading["state"].as_str().unwrap_or("");
        let active = snapshot["active_tool"]
            .as_u64()
            .map(|i| i as usize)
            .filter(|&i| matches!(status, "printing" | "paused") && !reels[i].empty);
        let signal = match status {
            "paused" | "cancelled" => GOLD,
            "not ready" | "error" => ALERT,
            _ => MINT,
        };
        let preview = reading["model"]["image"]
            .as_str()
            .filter(|_| {
                matches!(
                    status,
                    "printing" | "paused" | "complete" | "error" | "cancelled"
                )
            })
            .map(PathBuf::from);
        Some(Self {
            reels,
            active,
            spinning: active.is_some_and(|i| i < MOUNTS.len()) && status == "printing",
            signal: signal.0,
            preview,
        })
    }

    pub(super) fn key(&self) -> String {
        // No temperatures, counters or elapsed time. Only redraw when the art changes.
        blake3::hash(&serde_json::to_vec(self).unwrap())
            .to_hex()
            .to_string()
    }

    pub(super) fn notes(&self) -> Value {
        let lines: Vec<_> = self
            .reels
            .iter()
            .enumerate()
            .map(|(i, reel)| {
                let material = if reel.empty {
                    "Empty"
                } else {
                    reel.material.as_deref().unwrap_or("Unknown")
                };
                let mut line = format!("Tool {} · {}", i + 1, material);
                for [r, g, b, _] in &reel.shades {
                    line.push_str(&format!(" #{r:02X}{g:02X}{b:02X}"));
                }
                if self.active == Some(i) {
                    line.push_str(" · Active");
                }
                line
            })
            .collect();
        json!(lines)
    }

    pub(super) fn description(&self) -> Value {
        if self.spinning {
            json!({"key":self.key(),"columns":COLUMNS,"rows":ROWS,"fps":10})
        } else {
            json!({"key":self.key()})
        }
    }

    pub(super) fn png(&self, cache: &Cache) -> Option<Vec<u8>> {
        let mut last = cache.0.lock().unwrap();
        let key = self.key();
        if let Some((id, bytes)) = &*last
            && id == &key
        {
            return Some(bytes.clone());
        }
        // The package icon has 32 px of padding on either side and 13 px above.
        let icon = image::load_from_memory(ICON)
            .ok()?
            .crop_imm(32, 13, 192, 230);
        let mut case = icon
            .resize_exact(360, 432, imageops::FilterType::Lanczos3)
            .into_rgba8();
        if let Some(art) = self
            .preview
            .as_ref()
            .and_then(|path| image::open(path).ok())
        {
            let art = art.thumbnail(103, 82).into_rgba8();
            imageops::overlay(
                &mut case,
                &art,
                211 - i64::from(art.width() / 2),
                348 - i64::from(art.height()),
            );
        }
        for (i, reel) in self.reels.iter().enumerate() {
            let x = 94 + i as i32 * 36;
            let y = 147 - i as i32 * 5;
            dot(
                &mut case,
                x,
                y,
                10,
                if self.active == Some(i) {
                    Rgba(self.signal)
                } else {
                    FLANGE
                },
            );
            dot(&mut case, x, y, 7, reel.shade(0.));
        }
        dot(&mut case, 216, 253, 5, Rgba(self.signal));
        let result = if self.spinning {
            let mut sheet = RgbaImage::new(168 * COLUMNS, 202 * ROWS);
            for frame in 0..FRAMES {
                let full = self.frame(&case, TAU * frame as f32 / FRAMES as f32);
                let small = imageops::resize(&full, 168, 202, imageops::FilterType::Triangle);
                imageops::replace(
                    &mut sheet,
                    &small,
                    i64::from(frame % COLUMNS * 168),
                    i64::from(frame / COLUMNS * 202),
                );
            }
            sheet
        } else {
            self.frame(&case, 0.)
        };
        let mut bytes = Vec::new();
        // Adjacent cells share most pixels. A scanline filter would obscure
        // these repetitions in the transparent printer body.
        PngEncoder::new_with_quality(&mut bytes, CompressionType::Default, FilterType::NoFilter)
            .write_image(
                result.as_raw(),
                result.width(),
                result.height(),
                image::ExtendedColorType::Rgba8,
            )
            .ok()?;
        *last = Some((key, bytes.clone()));
        Some(bytes)
    }

    fn frame(&self, case: &RgbaImage, angle: f32) -> RgbaImage {
        let mut canvas = case.clone();
        for i in 0..MOUNTS.len() {
            let active = self.active == Some(i);
            self.reels[i].draw(
                &mut canvas,
                i,
                if active { angle } else { 0. },
                if active { Rgba(self.signal) } else { FLANGE },
            );
        }
        canvas
    }
}

fn dot(canvas: &mut RgbaImage, x: i32, y: i32, r: i32, ink: Ink) {
    for dy in -r..=r {
        for dx in -r..=r {
            if dx * dx + dy * dy <= r * r {
                canvas.put_pixel((x + dx) as u32, (y + dy) as u32, ink);
            }
        }
    }
}

impl Reel {
    fn shade(&self, fraction: f32) -> Ink {
        let index = (fraction * self.shades.len() as f32) as usize;
        self.shades.get(index).copied().map(Rgba).unwrap_or(UNKNOWN)
    }

    // Project two offset elliptical flanges and the winding between them.
    // The three cutouts and the white registration mark turn with the spindle.
    fn draw(&self, canvas: &mut RgbaImage, i: usize, angle: f32, edge: Ink) {
        let (cx, cy) = MOUNTS[i];
        for dy in -54..=54 {
            for dx in -42..=42 {
                let x = dx as f32 / 50.;
                let y = dy as f32 / 50. + 0.13 * x;
                let u = x / 0.44;
                let v = y - 0.25 * u;
                let radius = u.hypot(v);
                let ink = if radius < 1. {
                    let phase = v.atan2(u) - angle;
                    if radius > 0.87 {
                        edge
                    } else if (radius - 0.25).abs() < 0.08
                        || (u - 0.62 * angle.cos()).hypot(v - 0.62 * angle.sin()) < 0.12
                    {
                        RIM
                    } else if self.empty || radius < 0.34 || (1.5 * phase).sin().abs() < 0.22 {
                        HUB
                    } else {
                        self.shade((phase / TAU).rem_euclid(1.))
                    }
                } else {
                    let back = (x - 0.37) / 0.44;
                    let h = if self.empty { 0.33 } else { 0.89 };
                    let along =
                        (x - 0.44 * (0.25 * y + (h * h - y * y).max(0.).sqrt()) / 1.0625) / 0.37;
                    if y.abs() < h && (0.0..1.0).contains(&along) {
                        let mut shade = if self.empty { HUB } else { self.shade(along) };
                        let light = 1. - 0.4 * y.max(0.) + 0.07 * (along * TAU * 3.).sin();
                        for c in &mut shade.0[..3] {
                            *c = (*c as f32 * light) as u8;
                        }
                        shade
                    } else if back.hypot(y - 0.25 * back) < 0.97 {
                        FLANGE
                    } else {
                        continue;
                    }
                };
                if let Some(pixel) =
                    canvas.get_pixel_mut_checked((cx + dx) as u32, (cy + dy) as u32)
                {
                    *pixel = ink;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn reading() -> Value {
        json!({"state":"printing","head":{"extruder":"extruder1"},
        "filament":{"filament_exist":[true,true,false,true],
            "filament_type":["PLA","PETG","NONE","PLA"],
            "filament_color_rgba":["102030ff","6757BCFF","FFFFFFFF","FF2222FF"],
            "filament_color_multi":[{},{"colors":["#6757BC","6757bc","XX","56BC75FF"]}]}})
    }
    fn diagram(data: &Value) -> Diagram {
        Diagram::new(&State {
            reading: Some(Ok(data.clone())),
            ..Default::default()
        })
        .unwrap()
    }

    #[test]
    fn live_windings_and_actual_tool_drive_motion() {
        let mut data = reading();
        let first = diagram(&data);
        assert_eq!(first.active, Some(1));
        assert_eq!(first.reels[0].shades, [[16, 32, 48, 255]]);
        assert_eq!(
            first.reels[1].shades,
            [[103, 87, 188, 255], [86, 188, 117, 255]]
        );
        assert!(first.reels[2].empty && first.reels[2].shades.is_empty());
        assert!(first.spinning);
        data["layer"] = json!(500);
        data["seconds"] = json!(75);
        assert_eq!(diagram(&data).key(), first.key());
        data["filament"]["filament_color_rgba"][0] = json!("fff000");
        assert_ne!(diagram(&data).key(), first.key());
        data["head"]["extruder"] = json!("extruder2");
        assert!(!diagram(&data).spinning);
        data["head"]["extruder"] = json!("missing");
        assert!(!diagram(&data).spinning);
        data["head"]["extruder"] = json!("extruder3");
        assert_eq!(diagram(&data).active, Some(3));
        assert!(!diagram(&data).spinning);
        data["head"]["extruder"] = json!("extruder");
        for status in [
            "paused",
            "complete",
            "standby",
            "cancelled",
            "not ready",
            "error",
        ] {
            data["state"] = json!(status);
            assert!(diagram(&data).description().get("fps").is_none());
        }
        assert!(Diagram::new(&State::default()).is_none());
    }

    #[test]
    fn only_the_active_visible_reel_rotates() {
        let mut data = reading();
        data["filament"]["filament_exist"][2] = json!(true);
        let blank = RgbaImage::new(360, 432);
        for (active, name) in TOOLS.iter().enumerate() {
            data["head"]["extruder"] = json!(name);
            let art = diagram(&data);
            let still = art.frame(&blank, 0.);
            let turned = art.frame(&blank, TAU / 4.);
            assert!(
                still
                    .enumerate_pixels()
                    .all(|(x, _, p)| x < 100 || p[3] == 0)
            );
            assert_eq!(art.spinning, active < MOUNTS.len());
            for (i, (x, y)) in MOUNTS.iter().enumerate() {
                let crop = |image: &RgbaImage| {
                    imageops::crop_imm(image, (*x - 16) as u32, (*y - 32) as u32, 32, 64).to_image()
                };
                assert_eq!(crop(&still) != crop(&turned), i == active);
            }
        }
    }

    #[test]
    fn printer_slots_take_priority_over_slicer_estimates() {
        let mut data = reading();
        data["filament"]["filament_color_multi"] = json!([]);
        data["filament"]["extruder_map_table"] = json!([1, 0, 2]);
        data["model"] = json!({"colours":"#232425;#998877"});
        assert_eq!(colors(&data, 1, true), ["#6757BC"]);
        data["filament"]["filament_color_rgba"][1] = json!("FFFFFFFF");
        assert_eq!(colors(&data, 1, false), ["#232425"]);
        data["filament"]["extruder_map_table"] = json!([1, 1]);
        assert!(colors(&data, 1, false).is_empty());
        data["filament"]["filament_exist"][1] = json!(false);
        assert!(colors(&data, 1, true).is_empty());
    }

    #[test]
    fn current_physical_color_wins_over_stale_multicolor_info() {
        let mut data = reading();
        data["filament"]["filament_color_rgba"][1] = json!("FFFFFFFF");
        assert_eq!(colors(&data, 1, true), ["#FFFFFF"]);
    }
}
