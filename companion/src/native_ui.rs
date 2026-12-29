use crate::State;
use serde_json::{Value, json};

pub fn monitor(state: &State) -> Value {
    let reading = state.monitor();
    let mut buttons = vec![json!({"label":"Printers","view":"printers","icon":"desktop"})];
    let connection = reading["connection"].as_str().unwrap_or("offline");
    if state.preferences.selected.is_some() {
        buttons.push(json!({"label":"Camera","view":"camera","icon":"video_camera"}));
        buttons.push(json!({"label":"Refresh","refresh":true}));
    }
    if connection != "ready" {
        let message = match connection {
            "unpaired" => "Choose Printers and enter the address shown on your printer.",
            "connecting" => "Connecting to the printer…",
            _ => "Can’t reach the printer. Check its address and local connection.",
        };
        return json!({"buttons":buttons,"blocks":[{"type":"text","text":message}]});
    }
    let job = &reading["job"];
    let file = job["name"].as_str().filter(|name| !name.is_empty());
    let title = file.unwrap_or("No active print");
    let mut summary =
        json!({"type":"summary","title":title,"status":activity(job["state"].as_str())});
    if file.is_some() {
        summary["detail"] = json!(timing(job));
        summary["progress"] = job["progress"].clone();
        if job["preview"] == true {
            summary["image"] = json!("preview");
            summary["view"] = json!("preview");
            summary["key"] = job["key"].clone();
        }
    }
    let mut items = vec![heater("Bed".into(), &reading["bed"], false)];
    for (index, tool) in reading["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let active = reading["active_tool"].as_u64() == Some(index as u64);
        items.push(heater(format!("Tool {}", index + 1), tool, active));
    }
    let xyz = reading["position"].as_array().and_then(|position| {
        Some(format!(
            "{:.1} / {:.1} / {:.1} mm",
            position.first()?.as_f64()?,
            position.get(1)?.as_f64()?,
            position.get(2)?.as_f64()?
        ))
    });
    json!({"buttons":buttons,"blocks":[summary,
        {"type":"tiles","title":"Temperatures","note":xyz,"items":items}]})
}

pub fn printers(state: &State, suggestions: &[Value]) -> Value {
    let choices: Vec<_> = state
        .preferences
        .hosts
        .iter()
        .map(|host| json!({"label": host, "value": host}))
        .collect();
    let mut blocks = vec![
        json!({"type":"text","text":"Enter the printer’s local IPv4 address. Use IP:port if Moonraker is on a port other than 7125."}),
        json!({"type":"form","label":"Printer address","placeholder":"192.168.1.42","submit":"Pair","action":"pair","next":"monitor"}),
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
            "unpaired" => "Pair a printer",
            "connecting" => "Connecting to the printer…",
            _ => "Printer offline",
        };
        return json!({"title":title});
    };
    let state = reading["state"].as_str();
    let progress = reading["progress"]
        .as_f64()
        .filter(|_| matches!(state, Some("printing" | "paused")));
    let file = reading["file"].as_str().filter(|name| !name.is_empty());
    let label = activity(state);
    let mut detail = label.to_owned();
    if let Some(value) = progress {
        detail.push_str(&format!(" · {:.0}%", value * 100.));
    }
    if let (Some(layer), Some(layers)) = (reading["layer"].as_u64(), reading["layers"].as_u64()) {
        detail.push_str(&format!(" · Layer {layer}/{layers}"));
    }
    if file.is_none() {
        if let Some(bed) = reading["bed"]["temperature"].as_f64() {
            detail = format!("Bed {bed:.0} °C");
        }
    }
    json!({"title":file.unwrap_or(label).chars().take(100).collect::<String>(),"detail":detail,"progress":progress})
}

fn heater(label: String, data: &Value, active: bool) -> Value {
    let value = data["temperature"]
        .as_f64()
        .map(|value| format!("{value:.0} °C"))
        .unwrap_or_else(|| "—".into());
    let note = match data["target"].as_f64() {
        Some(target) if target > 0. => format!("Target {target:.0} °C"),
        Some(_) => "Off".into(),
        None => "—".into(),
    };
    let material = if data["loaded"] == false {
        Some("Empty spool")
    } else {
        data["material"].as_str()
    };
    json!({"label":label,"value":value,"note":note,"detail":material,"color":data["color"],"active":active,
        "description": if active { "Active tool" } else { "" }})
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

fn timing(job: &Value) -> String {
    let mut parts = Vec::new();
    if let (Some(layer), Some(layers)) = (job["layer"].as_u64(), job["layers"].as_u64()) {
        parts.push(format!("Layer {layer} / {layers}"));
    }
    let elapsed = job["elapsed"].as_f64().unwrap_or_default();
    if elapsed > 0. {
        parts.push(format!("{} elapsed", duration(elapsed)));
    }
    if let Some(left) = job["estimated"].as_f64().filter(|s| *s > elapsed) {
        if matches!(job["state"].as_str(), Some("printing" | "paused")) {
            parts.push(format!("{} remaining", duration(left - elapsed)));
        }
    }
    if let Some(speed) = job["speed"].as_f64().filter(|s| *s > 0.) {
        parts.push(format!("{:.0}% speed", speed * 100.));
    }
    if let Some(height) = job["height"].as_f64().filter(|s| *s > 0.) {
        parts.push(format!("{height:.1} mm tall"));
    }
    if let Some(layer_height) = job["layer_height"].as_f64().filter(|s| *s > 0.) {
        parts.push(format!("{layer_height:.2} mm layers"));
    }
    parts.join(" · ")
}

fn duration(seconds: f64) -> String {
    let seconds = seconds.max(0.).round() as u64;
    if seconds >= 3600 {
        format!("{}h {:02}m", seconds / 3600, seconds / 60 % 60)
    } else {
        format!("{}m {:02}s", seconds / 60, seconds % 60)
    }
}
