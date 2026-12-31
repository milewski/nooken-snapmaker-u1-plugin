//! Project read-only U1 telemetry onto this plugin's authored printer parts.
use crate::{State, TOOLS, illustration, model};
use serde_json::{Map, Value, json};

const MODEL_ID: &str = "snapmaker-u1-model";
const BED_SPAN_MM: f64 = 270.;
// Metres and pivots from models/snapmaker-u1.glb and the original printer rig.
const MODEL_SCALE: f64 = 1.36 / 1.46;
const TRAVEL: f64 = 0.540 * MODEL_SCALE;
const METRES_PER_MM: f64 = TRAVEL / BED_SPAN_MM;
const BED_CEILING: f64 = 0.655 * MODEL_SCALE;
const BED_Y: f64 = 0.1071233;
const BED_Z: f64 = 0.06893151;
const CARRIAGE_Z: f64 = 0.07079452;
const DOCK_Z: f64 = -0.3400000;
const DOCK_X: [f64; 4] = [-0.23194522, -0.07731507, 0.07731507, 0.23194522];
const PRINT_FOOT: f64 = (0.007 + 0.0027) * MODEL_SCALE;
const REEL_RADIUS_MM: f64 = 65.;

#[derive(Default)]
pub(super) struct Reels {
    angles: [f64; 4],
    previous: Option<(usize, f64)>,
}

impl Reels {
    pub(super) fn observe(&mut self, reading: Option<&Value>) {
        let next = reading
            .filter(|value| value["state"] == "printing")
            .and_then(|value| {
                let tool = active_tool(value)?;
                let e = number(&value["motion"]["live_position"][3])?;
                Some((tool, e))
            });
        if let (Some((previous_tool, previous_e)), Some((tool, e))) = (self.previous, next)
            && previous_tool == tool
        {
            let advance = e - previous_e;
            // Retractions and coordinate resets don't feed a new length off the spool.
            if (0. ..=30.).contains(&advance) {
                self.angles[tool] = (self.angles[tool] + advance / REEL_RADIUS_MM)
                    .rem_euclid(std::f64::consts::TAU);
            }
        }
        self.previous = next;
    }
}

fn number(value: &Value) -> Option<f64> {
    value.as_f64().filter(|value| value.is_finite())
}

fn position(reading: &Value) -> Option<[f64; 3]> {
    let axes = |value: &Value| Some([number(&value[0])?, number(&value[1])?, number(&value[2])?]);
    axes(&reading["motion"]["live_position"]).or_else(|| axes(&reading["head"]["position"]))
}

fn active_tool(reading: &Value) -> Option<usize> {
    let tool = reading["head"]["extruder"].as_str()?;
    TOOLS.iter().position(|&name| name == tool)
}

fn fraction(reading: &Value, head: Option<[f64; 3]>) -> f64 {
    if reading["state"] == "complete" {
        return 1.;
    }
    if let (Some(layer), Some(total)) = (number(&reading["layer"]), number(&reading["layers"]))
        && layer >= 0.
        && total > 0.
    {
        return (layer / total).clamp(0., 1.);
    }
    if let (Some(head), Some(height)) = (head, number(&reading["model"]["height"]))
        && height > 0.
    {
        return (head[2] / height).clamp(0., 1.);
    }
    number(&reading["progress"])
        .unwrap_or_default()
        .clamp(0., 1.)
}

fn preview_pose(reading: &Value, preview: model::Preview, progress: f64) -> Value {
    let (offset, size) = if let Some([low, high]) = preview.bounds {
        let center_x = (low[0] + high[0]) as f64 / 2.;
        let center_y = (low[1] + high[1]) as f64 / 2.;
        let span =
            |axis: usize| ((high[axis] - low[axis]) as f64 * METRES_PER_MM).clamp(0.001, TRAVEL);
        (
            [
                ((center_x - BED_SPAN_MM / 2.) * METRES_PER_MM).clamp(-TRAVEL / 2., TRAVEL / 2.),
                PRINT_FOOT,
                ((BED_SPAN_MM / 2. - center_y) * METRES_PER_MM).clamp(-TRAVEL / 2., TRAVEL / 2.),
            ],
            [span(0), span(2), span(1)],
        )
    } else {
        let height = number(&reading["model"]["height"]).unwrap_or(135.);
        (
            [0., PRINT_FOOT, 0.],
            [
                TRAVEL,
                (height * METRES_PER_MM).clamp(0.001, TRAVEL),
                TRAVEL,
            ],
        )
    };
    json!({"key":preview.key,"offset":offset,"size":size,"progress":progress})
}

pub(super) fn snapshot(state: &State, model: &model::Cache) -> Option<Value> {
    let reading = state.reading.as_ref()?.as_ref().ok()?;
    let working = matches!(reading["state"].as_str(), Some("printing" | "paused"));
    let job = working
        || matches!(
            reading["state"].as_str(),
            Some("complete" | "cancelled" | "error")
        );
    let head = position(reading);
    let progress = fraction(reading, head);
    let mut parts = Map::new();
    if working || job || reading["state"] == "standby" {
        let mut room = TRAVEL * progress;
        if let Some([x, y, z]) = head {
            let head_x = (x.clamp(0., BED_SPAN_MM) - BED_SPAN_MM / 2.) * METRES_PER_MM;
            let head_z = BED_Z + (BED_SPAN_MM / 2. - y.clamp(0., BED_SPAN_MM)) * METRES_PER_MM;
            let offset_z = head_z - CARRIAGE_Z;
            parts.insert("Carriage".into(), json!({"offset":[head_x,0.,offset_z]}));
            parts.insert("Rails".into(), json!({"offset":[0.,0.,offset_z]}));
            if working && let Some(tool) = active_tool(reading) {
                parts.insert(
                    format!("Dock{tool}"),
                    json!({"offset":[head_x-DOCK_X[tool],0.,head_z-DOCK_Z]}),
                );
            }
            room = z.clamp(0., BED_SPAN_MM) * METRES_PER_MM;
        }
        if reading["state"] == "complete"
            && let Some(height) = number(&reading["model"]["height"])
        {
            room = room.max(height.clamp(0., BED_SPAN_MM) * METRES_PER_MM);
        }
        parts.insert(
            "Bed".into(),
            json!({"offset":[0.,BED_CEILING-room-BED_Y,0.]}),
        );
    }

    for index in 0..TOOLS.len() {
        let filament = &reading["filament"];
        let visible = filament["filament_exist"][index] != false;
        let material = filament["filament_type"][index]
            .as_str()
            .is_some_and(|name| !name.is_empty() && !name.eq_ignore_ascii_case("NONE"));
        let color = illustration::physical_colors(reading, index, material)
            .into_iter()
            .next();
        let angle = [state.reels.angles[index], 0., 0.];
        parts.insert(
            format!("Spool{index}"),
            json!({"visible":visible,"rotation":angle}),
        );
        let mut winding = json!({"visible":visible,"rotation":angle});
        if let Some(color) = color {
            winding["color"] = json!(color);
        }
        parts.insert(format!("Filament{index}"), winding);
    }

    let mut model_pose = json!({"active":state.printing(),"parts":parts});
    if job && let Some(preview) = model.preview(state) {
        model_pose["preview"] = preview_pose(reading, preview, progress);
    }
    Some(json!({ (MODEL_ID): model_pose }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(state: &str, e: f64) -> Value {
        json!({"state":state,"progress":0.42,"layer":8,"layers":100,
            "source":"test.gcode","job":"one",
            "model":{"height":92.,"colours":["#DADATA"]},
            "head":{"position":[0,270,5,0],"extruder":"extruder1"},
            "motion":{"live_position":[135,135,20,e]},
            "filament":{"filament_exist":[true,true,false,true],
                "filament_type":["PLA","PLA","NONE","PETG"],
                "filament_color_rgba":["112233FF","FFFFFFFF","ABCDEFff","068A88FF"],
                "filament_color_multi":[{},{"colors":["99AAEE"]},{},{}]}})
    }

    #[test]
    fn smoke_uses_the_live_head_and_physical_spool_slots() {
        let mut state = State::default();
        state.preferences.selected = Some("127.0.0.1:7125".into());
        state.reading = Some(Ok(reading("printing", 12.)));
        let model = model::Cache::default();
        let pose = snapshot(&state, &model).unwrap();
        let parts = &pose[MODEL_ID]["parts"];
        assert_eq!(
            parts["Carriage"]["offset"],
            json!([0., 0., BED_Z - CARRIAGE_Z])
        );
        assert_eq!(parts["Dock1"]["offset"][0], json!(-DOCK_X[1]));
        assert!(parts.get("Dock2").is_none());
        assert_eq!(parts["Filament1"]["color"], "#FFFFFF");
        assert_eq!(parts["Filament2"]["visible"], false);
        assert_eq!(pose[MODEL_ID]["preview"]["progress"], 0.08);
        assert_eq!(pose[MODEL_ID]["preview"]["key"].as_str().unwrap().len(), 64);
        assert!(!pose.to_string().contains("test.gcode"));
        assert!(snapshot(&State::default(), &model).is_none());
    }

    #[test]
    fn pauses_retractions_and_resets_do_not_animate_a_spool() {
        let mut reels = Reels::default();
        for (status, e) in [
            ("printing", 10.),
            ("printing", 13.),
            ("paused", 20.),
            ("paused", 25.),
            ("printing", 15.),
            ("printing", -12.),
            ("printing", 500.),
        ] {
            reels.observe(Some(&reading(status, e)));
        }
        assert_eq!(reels.angles, [0., 3. / REEL_RADIUS_MM, 0., 0.]);
    }
}
