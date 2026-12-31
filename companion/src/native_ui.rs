use crate::State;
use serde_json::{Value, json};

pub fn monitor(state: &State) -> Value {
    let reading = state.monitor();
    let connection = reading["connection"].as_str().unwrap_or("offline");
    if connection == "unpaired" {
        return json!({
            "buttons":[{"label":"Add printer","view":"printers","icon":"plus","primary":true}],
            "blocks":[{"type":"text","text":"Find your printer’s IP address in Settings → Wi-Fi on its touchscreen."}],
        });
    }

    let mut buttons = vec![json!({"label":"Printers","view":"printers","icon":"desktop"})];
    if state.preferences.selected.is_some() {
        buttons
            .push(json!({"label":"Camera","view":"camera","icon":"video_camera","primary":true}));
        buttons.push(json!({"label":"Refresh","refresh":true}));
    }
    if connection != "ready" {
        let message = match connection {
            "connecting" => "Connecting to the printer…",
            _ => "Can’t reach the printer. Check its address and local connection.",
        };
        return json!({"buttons":buttons,"blocks":[{"type":"text","text":message}]});
    }

    let job = &reading["job"];
    let file = job["name"].as_str().filter(|name| !name.is_empty());
    let mut summary = json!({"type":"summary","title":file.unwrap_or("No active print"),
        "status":activity(job["state"].as_str())});
    if file.is_some() {
        summary["progress"] = job["progress"].clone();
        let mut facts = vec![
            fact("Layer", layer(job)),
            fact("Elapsed", job["elapsed"].as_f64().map(duration)),
        ];
        if is_running(job) {
            facts.push(fact(
                "Remaining",
                remaining(job["elapsed"].as_f64(), job["estimated"].as_f64()),
            ));
        }
        summary["facts"] = json!(facts);
        if job["preview"] == true {
            summary["image"] = json!("preview");
            summary["view"] = json!("preview");
            summary["key"] = job["key"].clone();
        } else if job["model"] == true {
            buttons.insert(0, json!({"label":"Model","view":"preview","icon":"build"}));
        }
    }

    let mut rows = vec![heater("Bed".into(), &reading["bed"], false)];
    for (index, tool) in reading["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let active = reading["active_tool"].as_u64() == Some(index as u64);
        rows.push(heater(format!("Tool {}", index + 1), tool, active));
    }
    let mut blocks = vec![
        summary,
        json!({"type":"table","title":"Temperatures & filament",
        "columns":[{"label":"Heater"},{"label":"Filament"},{"label":"Current","numeric":true},{"label":"Target","numeric":true}],
        "rows":rows}),
    ];

    let mut details = Vec::new();
    if file.is_some() {
        details.extend([
            fact(
                "Print speed",
                job["speed"].as_f64().map(|n| format!("{:.0}%", n * 100.)),
            ),
            fact(
                "Model height",
                job["height"].as_f64().map(|n| format!("{n:.1} mm")),
            ),
            fact(
                "Layer height",
                job["layer_height"].as_f64().map(|n| format!("{n:.2} mm")),
            ),
        ]);
    }
    if let Some(position) = reading["position"].as_array() {
        for (index, label) in ["Toolhead X", "Toolhead Y", "Toolhead Z"]
            .into_iter()
            .enumerate()
        {
            details.push(fact(
                label,
                position
                    .get(index)
                    .and_then(Value::as_f64)
                    .map(|n| format!("{n:.1} mm")),
            ));
        }
    }
    if !details.is_empty() {
        blocks.push(json!({"type":"facts","items":details}));
    }
    json!({"buttons":buttons,"blocks":blocks})
}

pub fn printers(state: &State, suggestions: &[Value]) -> Value {
    let choices: Vec<_> = state
        .preferences
        .hosts
        .iter()
        .map(|host| json!({"label": host, "value": host}))
        .collect();
    let mut blocks = vec![
        json!({"type":"text","text":"Find the IP address in Settings → Wi-Fi on your Snapmaker U1. Add :port if Moonraker uses a port other than 7125."}),
        json!({"type":"form","label":"Printer IP address","placeholder":"192.168.1.42","submit":"Add printer","action":"pair","next":"monitor"}),
    ];
    if !choices.is_empty() {
        blocks.push(json!({"type":"select","label":"Saved printer","selected":state.preferences.selected,
            "items":choices,"submit":"Open","action":"select","next":"monitor","remove":{"submit":"Forget","action":"forget"}}));
    }
    let known: Vec<_> = suggestions
        .iter()
        .filter_map(|suggestion| {
            let address = suggestion["host"].as_str()?;
            if state.preferences.hosts.iter().any(|saved| saved == address) {
                return None;
            }
            let name = suggestion["name"].as_str().unwrap_or(address);
            Some(json!({"label": name, "value": address}))
        })
        .take(16)
        .collect();
    if !known.is_empty() {
        blocks.push(
            json!({"type":"select","label":"Printers saved in your slicer","items":known,
            "submit":"Pair","action":"pair","next":"monitor"}),
        );
    }
    json!({"blocks":blocks})
}

pub fn widget(state: &State) -> Value {
    let Some(Ok(reading)) = &state.reading else {
        let title = match state.connection() {
            "unpaired" => "Add printer",
            "connecting" => "Connecting…",
            _ => "Printer offline",
        };
        return json!({"title":title, "tone":if state.connection()=="offline" {"error"} else {"normal"}});
    };
    let status = activity(reading["state"].as_str());
    let tone = match reading["state"].as_str() {
        Some("error" | "not ready") => "error",
        Some("paused" | "cancelled") => "warning",
        _ => "normal",
    };
    let Some(file) = reading["file"].as_str().filter(|name| !name.is_empty()) else {
        let bed = reading["bed"]["temperature"]
            .as_f64()
            .map(|n| format!("Bed {n:.0} °C"));
        return json!({"title":status,"detail":bed,"tone":tone});
    };
    let file = file
        .strip_suffix(".gcode")
        .filter(|stem| !stem.is_empty())
        .unwrap_or(file);
    let seconds = reading["seconds"].as_f64();
    let time = if is_running(reading) {
        remaining(seconds, reading["model"]["estimated"].as_f64()).map(|s| format!("{s} left"))
    } else {
        None
    }
    .or_else(|| seconds.map(duration).map(|s| format!("{s} elapsed")));
    let layer = layer(reading).map(|s| format!("Layer {}", s.replace(" / ", "/")));
    let detail = [time, layer]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
    json!({"title":file.chars().take(100).collect::<String>(),"status":status,
        "detail":detail,"progress":reading["progress"],"tone":tone})
}

fn heater(label: String, data: &Value, active: bool) -> Value {
    let value = data["temperature"].as_f64().map(|n| format!("{n:.0} °C"));
    let target = data["target"].as_f64().map(|n| {
        if n > 0. {
            format!("{n:.0} °C")
        } else {
            "Off".into()
        }
    });
    let material = if data["loaded"] == false {
        Some("Empty spool")
    } else {
        data["material"].as_str()
    };
    json!({"active":active, "cells":[
        {"text":label,"badge":active.then_some("Active")},
        {"text":material,"color":data["color"]}, value, target
    ]})
}

fn fact(label: &str, value: Option<String>) -> Value {
    json!({"label":label, "value":value})
}

fn is_running(job: &Value) -> bool {
    matches!(job["state"].as_str(), Some("printing" | "paused"))
}

fn layer(job: &Value) -> Option<String> {
    let current = job["layer"].as_u64()?;
    Some(match job["layers"].as_u64().filter(|n| *n > 0) {
        Some(total) => format!("{current} / {total}"),
        None => current.to_string(),
    })
}

fn remaining(seconds: Option<f64>, estimate: Option<f64>) -> Option<String> {
    let left = estimate? - seconds?;
    (left > 0.).then(|| duration(left))
}

fn activity(state: Option<&str>) -> &'static str {
    match state {
        Some("printing") => "Printing",
        Some("paused") => "Paused",
        Some("complete") => "Print complete",
        Some("cancelled") => "Print cancelled",
        Some("error") => "Print error",
        Some("not ready") => "Printer starting",
        _ => "Ready",
    }
}

fn duration(seconds: f64) -> String {
    let seconds = seconds.max(0.).round() as u64;
    if seconds >= 3600 {
        format!("{}h {:02}m", seconds / 3600, seconds / 60 % 60)
    } else {
        format!("{}m {:02}s", seconds / 60, seconds % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Preferences;

    fn sample(reading: Value) -> State {
        State {
            preferences: Preferences {
                selected: Some("127.0.0.1:7125".into()),
                ..Default::default()
            },
            reading: Some(Ok(reading)),
            ..Default::default()
        }
    }

    #[test]
    fn dashboard_and_widget_agree_at_zero_and_completion() {
        let mut job = json!({"file":"Boat.gcode","state":"printing","layer":0,"layers":40,
            "progress":0,"seconds":0,"model":{"estimated":1800},"head":{"position":[0,20,0.3]}});
        let start = sample(job.clone());
        let blocks = &monitor(&start)["blocks"];
        let card = widget(&start);
        assert_eq!(blocks[0]["progress"], card["progress"]);
        assert_eq!(blocks[0]["facts"][0]["value"], "0 / 40");
        assert_eq!(blocks[0]["facts"][2]["value"], "30m 00s");
        assert_eq!(card["title"], "Boat");
        assert_eq!(card["detail"], "30m 00s left · Layer 0/40");
        assert_eq!(blocks[2]["items"][3]["value"], "0.0 mm");
        job["state"] = json!("complete");
        job["layer"] = json!(40);
        job["seconds"] = json!(1700);
        job["progress"] = json!(1);
        let done = sample(job);
        let summary = &monitor(&done)["blocks"][0];
        let card = widget(&done);
        assert_eq!(summary["facts"].as_array().unwrap().len(), 2);
        assert_eq!(summary["progress"], card["progress"]);
        assert_eq!(summary["status"], card["status"]);
        assert_eq!(card["detail"], "28m 20s elapsed · Layer 40/40");
    }

    #[test]
    fn model_action_uses_the_actual_source_even_if_the_name_is_truncated() {
        let file = format!("{}.GCODE", "a".repeat(140));
        let job = sample(json!({"file":file,"source":file,"model":{}}));
        let ui = monitor(&job);
        assert_eq!(ui["buttons"][0]["view"], "preview");
        assert!(ui["blocks"][0].get("image").is_none());
        let other = monitor(&sample(json!({"file":"part.bin","source":"part.bin"})));
        assert!(
            !other["buttons"]
                .as_array()
                .unwrap()
                .iter()
                .any(|b| b["view"] == "preview")
        );
    }

    #[test]
    fn absent_values_are_not_zero_or_off() {
        let state = sample(
            json!({"state":"paused","file":"Cube.gcode","seconds":60,"model":{"estimated":50},
            "bed":{"temperature":0,"target":0},"filament":{"filament_exist":[false]}}),
        );
        let blocks = &monitor(&state)["blocks"];
        assert!(blocks[0]["facts"][2]["value"].is_null());
        assert!(blocks[0]["progress"].is_null());
        assert_eq!(widget(&state)["detail"], "1m 00s elapsed");
        let rows = &blocks[1]["rows"];
        assert_eq!(rows[0]["cells"][2], "0 °C");
        assert_eq!(rows[0]["cells"][3], "Off");
        assert_eq!(rows[1]["cells"][1]["text"], "Empty spool");
        assert!(rows[1]["cells"][3].is_null());
        let idle = sample(json!({"state":"standby","progress":1}));
        assert!(widget(&idle).get("progress").is_none());
        assert!(monitor(&idle)["blocks"][0].get("progress").is_none());
    }
}
