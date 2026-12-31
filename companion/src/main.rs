mod camera;
mod illustration;
mod model;
mod native_ui;
mod printer;
mod world_model;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

const MANIFEST: &str = include_str!("../../plugin.json");
const DASHBOARD: &str = include_str!("../web/dashboard.html");
const STYLE: &str = include_str!("../web/dashboard.css");
const SCRIPT: &str = include_str!("../web/dashboard.js");
const ICON: &[u8] = include_bytes!("../../docs/media/snapmaker-u1-icon.png");
const TOOLS: [&str; 4] = ["extruder", "extruder1", "extruder2", "extruder3"];

#[derive(Clone, Default, Deserialize, Serialize)]
struct Preferences {
    hosts: Vec<String>,
    selected: Option<String>,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum Change {
    Pair { host: String },
    Select { host: String },
    Forget { host: String },
}

#[derive(Default)]
struct State {
    preferences: Preferences,
    reading: Option<Result<Value, String>>,
    generation: u64,
    reels: world_model::Reels,
}

struct App {
    root: PathBuf,
    authority: String,
    state: Mutex<State>,
    suggestions: Vec<Value>,
    camera: camera::Feed,
    illustration: illustration::Cache,
    model: model::Cache,
}

impl State {
    fn printing(&self) -> bool {
        self.reading
            .as_ref()
            .and_then(|reading| reading.as_ref().ok())
            .is_some_and(|reading| reading["state"] == "printing")
    }

    fn observe_motion(&mut self, result: Result<Value, String>) {
        let Some(Ok(reading)) = &mut self.reading else {
            return;
        };
        if let Ok(sample) = result {
            reading["motion"] = sample["motion"].clone();
            for key in ["state", "layer", "layers", "head", "progress"] {
                if !sample[key].is_null() {
                    reading[key] = sample[key].clone();
                }
            }
            self.reels.observe(Some(reading));
        } else {
            // A missed sample is not extrusion. The full status request still
            // controls the connection state and clears a lost printer reading.
            self.reels.observe(None);
        }
    }

    fn connection(&self) -> &'static str {
        match (&self.preferences.selected, &self.reading) {
            (None, _) => "unpaired",
            (_, None) => "connecting",
            (_, Some(Err(_))) => "offline",
            (_, Some(Ok(_))) => "ready",
        }
    }

    fn status(&self) -> Value {
        let Some(Ok(reading)) = &self.reading else {
            return json!({"state": self.connection()});
        };
        let layer = |key: &str| {
            reading[key]
                .as_u64()
                .and_then(|value| u32::try_from(value).ok())
        };
        let printer_state = reading["state"]
            .as_str()
            .filter(|state| {
                matches!(
                    *state,
                    "printing" | "paused" | "complete" | "error" | "cancelled" | "not ready"
                )
            })
            .unwrap_or("standby");
        let extruder = reading["head"]["extruder"].as_str();
        json!({
            "state": "ready",
            "printer_state": printer_state,
            "progress": reading["progress"].as_f64().map(|value| (value * 100.).round() as u8),
            "layer": layer("layer"),
            "layers": layer("layers").filter(|value| *value > 0),
            "tool": TOOLS.iter().position(|name| Some(*name) == extruder),
            "bed": reading["bed"]["temperature"].as_f64().map(|value| value.round() as i16),
        })
    }

    fn dashboard(&self, suggestions: &[Value]) -> Value {
        let mut reading = self
            .reading
            .as_ref()
            .and_then(|result| result.as_ref().ok())
            .cloned();
        if let Some(fields) = reading.as_mut().and_then(Value::as_object_mut) {
            fields.remove("source");
            fields.remove("job");
            fields.remove("job_duration");
            fields.remove("job_state");
        }
        if let Some(model) = reading
            .as_mut()
            .and_then(|reading| reading["model"].as_object_mut())
        {
            let has_thumbnail = model.remove("image").is_some_and(|image| image.is_string());
            model.insert("thumbnail".into(), json!(has_thumbnail));
        }
        let error = self
            .reading
            .as_ref()
            .and_then(|result| result.as_ref().err());
        json!({
            "connection": self.connection(),
            "preferences": self.preferences,
            "suggestions": suggestions,
            "reading": reading,
            "error": error,
        })
    }

    fn monitor(&self) -> Value {
        let Some(Ok(reading)) = &self.reading else {
            return json!({"connection": self.connection()});
        };
        let thumbnail = reading["model"]["image"].as_str();
        let active_tool = TOOLS
            .iter()
            .position(|name| Some(*name) == reading["head"]["extruder"].as_str());
        let filament = &reading["filament"];
        let tools: Vec<_> = (0..TOOLS.len())
            .map(|index| {
                let heater = &reading["tools"][index];
                let loaded = filament["filament_exist"][index].as_bool();
                let mut tool = json!({"temperature":heater["temperature"],"target":heater["target"],"loaded":loaded});
                if loaded != Some(false) {
                    let material = filament["filament_type"][index]
                        .as_str()
                        .filter(|value| !value.eq_ignore_ascii_case("NONE"))
                        .map(|value| value.chars().take(24).collect::<String>());
                    let colors = illustration::colors(reading, index, material.is_some());
                    tool["material"] = json!(material);
                    tool["color"] = json!(colors.first());
                    tool["colors"] = json!(colors);
                }
                tool
            })
            .collect();
        let name = reading["file"]
            .as_str()
            .map(|value| value.chars().take(120).collect::<String>());
        json!({
            "connection": self.connection(),
            "job": {"name": name,"state": reading["state"],"progress":reading["progress"],
                "layer":reading["layer"],"layers":reading["layers"],"elapsed":reading["seconds"],
                "speed":reading["speed"],"height":reading["model"]["height"],"layer_height":reading["model"]["layer_height"],
                "estimated":reading["model"]["estimated"],"preview":thumbnail.is_some(),
                "model":reading["source"].as_str().is_some_and(model::supported),
                "key":thumbnail.map(|path| blake3::hash(path.as_bytes()).to_hex().to_string())},
            "bed":reading["bed"],"tools":tools,"position":reading["head"]["position"],"active_tool":active_tool
        })
    }
}

impl App {
    fn change(&self, change: Change) -> Result<(), String> {
        let mut state = self.state.lock().unwrap();
        let mut preferences = state.preferences.clone();
        match change {
            Change::Pair { host } => {
                let base = printer::base_url(&host)?;
                let host = format!(
                    "{}:{}",
                    base.host_str().unwrap(),
                    base.port_or_known_default().unwrap()
                );
                if host == self.authority {
                    return Err("Enter the printer address from its network settings.".into());
                }
                if !preferences.hosts.contains(&host) {
                    if preferences.hosts.len() == 16 {
                        return Err("Forget a saved printer before adding another.".into());
                    }
                    preferences.hosts.push(host.clone());
                }
                preferences.selected = Some(host);
            }
            Change::Select { host } => {
                if !preferences.hosts.contains(&host) {
                    return Err("Choose a saved printer.".into());
                }
                preferences.selected = Some(host);
            }
            Change::Forget { host } => {
                preferences.hosts.retain(|saved| saved != &host);
                if preferences.selected.as_ref() == Some(&host) {
                    preferences.selected = preferences.hosts.first().cloned();
                }
            }
        }
        self.save(&preferences).map_err(|err| {
            eprintln!("Could not save printer settings: {err}");
            "Could not save printer settings.".to_owned()
        })?;
        if state.preferences.selected != preferences.selected {
            state.generation += 1;
            state.reading = None;
            state.reels = world_model::Reels::default();
        }
        state.preferences = preferences;
        Ok(())
    }

    fn save(&self, preferences: &Preferences) -> io::Result<()> {
        let temporary = self.root.join("printers.tmp");
        fs::write(&temporary, serde_json::to_vec_pretty(preferences)?)?;
        fs::rename(temporary, self.root.join("printers.json"))
    }

    fn poll(&self) {
        const FULL_INTERVAL: Duration = Duration::from_secs(2);
        const MOTION_INTERVAL: Duration = Duration::from_millis(250);
        let mut last_full: Option<(u64, Instant)> = None;
        loop {
            let (selected, generation, printing, full, previous) = {
                let state = self.state.lock().unwrap();
                let full = last_full.is_none_or(|(seen, at)| {
                    seen != state.generation || at.elapsed() >= FULL_INTERVAL
                });
                let previous = if full {
                    state
                        .reading
                        .as_ref()
                        .and_then(|reading| reading.as_ref().ok())
                        .cloned()
                } else {
                    None
                };
                (
                    state.preferences.selected.clone(),
                    state.generation,
                    state.printing(),
                    full,
                    previous,
                )
            };
            let Some(host) = selected else {
                std::thread::sleep(FULL_INTERVAL);
                continue;
            };
            if full {
                last_full = Some((generation, Instant::now()));
                let result = printer::query(&self.root, &host, previous.as_ref());
                let mut state = self.state.lock().unwrap();
                if state.generation == generation {
                    state.reels.observe(result.as_ref().ok());
                    state.reading = Some(result);
                }
            } else if printing {
                let motion = printer::motion(&host);
                let mut state = self.state.lock().unwrap();
                if state.generation == generation {
                    state.observe_motion(motion);
                }
            }
            let printing = self.state.lock().unwrap().printing();
            std::thread::sleep(if printing {
                MOTION_INTERVAL
            } else {
                FULL_INTERVAL
            });
        }
    }

    fn handle(&self, mut request: Request) {
        let header = |name: &'static str| {
            request
                .headers()
                .iter()
                .find(|header| header.field.equiv(name))
                .map(|header| header.value.as_str())
        };
        let method = request.method();
        let origin = format!("http://{}", self.authority);
        if header("Host") != Some(self.authority.as_str())
            || (*method == Method::Post && header("Origin") != Some(origin.as_str()))
        {
            respond(
                request,
                403,
                "text/plain; charset=utf-8",
                b"Open the companion at its loopback address.".to_vec(),
                None,
            );
            return;
        }
        let path = request.url().split('?').next().unwrap_or("");
        let mut preview_key = None;
        let (code, content_type, content) = match (method, path) {
            (&Method::Get, "/dashboard" | "/") => (
                200,
                "text/html; charset=utf-8",
                DASHBOARD.as_bytes().to_vec(),
            ),
            (&Method::Get, "/dashboard.css") => {
                (200, "text/css; charset=utf-8", STYLE.as_bytes().to_vec())
            }
            (&Method::Get, "/dashboard.js") => (
                200,
                "text/javascript; charset=utf-8",
                SCRIPT.as_bytes().to_vec(),
            ),
            (&Method::Get, "/icon.png") => (200, "image/png", ICON.to_vec()),
            (&Method::Get, "/status") => {
                let state = self.state.lock().unwrap();
                let mut status = state.status();
                status["companion"] = json!("snapmaker-u1");
                status["companion_version"] = json!(env!("CARGO_PKG_VERSION"));
                status["widget"] = native_ui::widget(&state);
                if let Some(diagram) = illustration::Diagram::new(&state) {
                    status["widget"]["art"] = diagram.description();
                    status["widget"]["notes"] = diagram.notes();
                }
                if let Some(models) = world_model::snapshot(&state, &self.model) {
                    status["models"] = models;
                }
                json_response(200, status)
            }
            (&Method::Get, "/readings") => {
                json_response(200, self.state.lock().unwrap().dashboard(&self.suggestions))
            }
            (&Method::Get, "/ui/monitor") => {
                json_response(200, native_ui::monitor(&self.state.lock().unwrap()))
            }
            (&Method::Get, "/ui/printers") => json_response(
                200,
                native_ui::printers(&self.state.lock().unwrap(), &self.suggestions),
            ),
            (&Method::Get, "/ui/illustration") => {
                // Snapshot the reading before encoding so camera and polling stay independent.
                let diagram = illustration::Diagram::new(&self.state.lock().unwrap());
                match diagram {
                    Some(diagram)
                        if header("If-Match")
                            .is_none_or(|tag| tag == format!("\"{}\"", diagram.key())) =>
                    {
                        image_response("image/png", diagram.png(&self.illustration))
                    }
                    _ => (412, "image/png", Vec::new()),
                }
            }
            (&Method::Get, "/ui/model") => {
                let state = self.state.lock().unwrap();
                let response = self.model.response(&state);
                if response.0 == 200 {
                    preview_key = self.model.preview(&state).map(|preview| preview.key);
                }
                response
            }
            (&Method::Get, "/thumbnail") => {
                let image = {
                    let state = self.state.lock().unwrap();
                    state
                        .reading
                        .as_ref()
                        .and_then(|result| result.as_ref().ok())
                        .and_then(|reading| reading["model"]["image"].as_str())
                        .map(PathBuf::from)
                };
                image_response("image/png", image.and_then(|path| fs::read(path).ok()))
            }
            (&Method::Get, "/camera" | "/monitor/camera") => {
                let (host, generation) = {
                    let state = self.state.lock().unwrap();
                    (state.preferences.selected.clone(), state.generation)
                };
                let content_type = if path == "/monitor/camera" {
                    "image/png"
                } else {
                    "image/jpeg"
                };
                match host.map(|host| self.camera.latest(host, generation)) {
                    Some(camera::Image::Frame(frame)) => {
                        let current = self.state.lock().unwrap().generation == generation;
                        let bytes = if path == "/monitor/camera" {
                            &frame.png
                        } else {
                            &frame.jpeg
                        };
                        image_response(content_type, current.then(|| bytes.clone()))
                    }
                    Some(camera::Image::Waiting) => (204, content_type, Vec::new()),
                    Some(camera::Image::Unavailable) => (503, content_type, Vec::new()),
                    None => (404, content_type, Vec::new()),
                }
            }
            (&Method::Post, "/printers" | "/ui/action") => {
                let native = path == "/ui/action";
                if !request.body_length().is_some_and(|length| length <= 4096) {
                    json_response(413, json!({"error":"Printer settings are too large."}))
                } else {
                    let mut data = Vec::new();
                    let change = request
                        .as_reader()
                        .take(4096)
                        .read_to_end(&mut data)
                        .ok()
                        .and_then(|_| {
                            if native {
                                let mut raw: Value = serde_json::from_slice(&data).ok()?;
                                raw["host"] = raw.get("value").cloned()?;
                                serde_json::from_value::<Change>(raw).ok()
                            } else {
                                serde_json::from_slice::<Change>(&data).ok()
                            }
                        });
                    match change.map(|change| self.change(change)) {
                        Some(Ok(())) => json_response(200, json!({"saved":true})),
                        Some(Err(error)) => json_response(400, json!({"error":error})),
                        None => json_response(400, json!({"error":"Invalid printer settings."})),
                    }
                }
            }
            _ => (404, "text/plain; charset=utf-8", b"Not found.".to_vec()),
        };
        respond(request, code, content_type, content, preview_key.as_deref());
    }
}

fn image_response(
    content_type: &'static str,
    image: Option<Vec<u8>>,
) -> (u16, &'static str, Vec<u8>) {
    image.map_or_else(
        || (404, content_type, Vec::new()),
        |bytes| (200, content_type, bytes),
    )
}

fn json_response(code: u16, value: Value) -> (u16, &'static str, Vec<u8>) {
    (code, "application/json", value.to_string().into_bytes())
}

fn respond(
    request: Request,
    code: u16,
    content_type: &str,
    content: Vec<u8>,
    preview_key: Option<&str>,
) {
    // These responses already have an exact length. Avoid chunked image
    // transfers, which require many separate polls on lower frame rate HUDs.
    let mut response = Response::from_data(content)
        .with_chunked_threshold(usize::MAX)
        .with_status_code(StatusCode(code));
    for (name, value) in [
        ("Content-Type", content_type),
        ("Cache-Control", "no-store"),
        ("X-Content-Type-Options", "nosniff"),
        (
            "Content-Security-Policy",
            "default-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'; style-src-attr 'unsafe-inline'",
        ),
    ] {
        response.add_header(Header::from_bytes(name, value).unwrap());
    }
    if let Some(key) = preview_key {
        response.add_header(Header::from_bytes("X-Nooken-Preview-Key", key).unwrap());
    }
    let _ = request.respond(response);
}

fn load_preferences(root: &Path) -> io::Result<Preferences> {
    match fs::read(root.join("printers.json")) {
        Ok(data) => Ok(serde_json::from_slice(&data)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Preferences::default()),
        Err(error) => Err(error),
    }
}

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let manifest: Value = serde_json::from_str(MANIFEST)?;
    let mut port = u16::try_from(manifest["local_service"]["port"].as_u64().unwrap())?;
    let mut root = dirs::config_dir()
        .ok_or("No configuration directory. Use --data-dir.")?
        .join("nooken-snapmaker-u1");
    let mut printer = None;
    let mut args = std::env::args().skip(1);
    while let Some(option) = args.next() {
        match option.as_str() {
            "--help" | "-h" => {
                println!(
                    "snapmaker-u1-companion [--printer IP[:PORT]] [--port PORT] [--data-dir DIRECTORY]"
                );
                return Ok(());
            }
            "--version" => {
                println!("snapmaker-u1-companion {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--port" => port = args.next().ok_or("Missing port")?.parse()?,
            "--data-dir" => root = PathBuf::from(args.next().ok_or("Missing data directory")?),
            "--printer" => printer = Some(args.next().ok_or("Missing printer address")?),
            _ => return Err(format!("Unknown option: {option}").into()),
        }
    }
    let server = Arc::new(Server::http(("127.0.0.1", port))?);
    let authority = server.server_addr().to_string();
    fs::create_dir_all(&root)?;
    let app = Arc::new(App {
        authority,
        state: Mutex::new(State {
            preferences: load_preferences(&root)?,
            ..State::default()
        }),
        root,
        suggestions: printer::known(),
        camera: camera::Feed::default(),
        illustration: illustration::Cache::default(),
        model: model::Cache::default(),
    });
    if let Some(host) = printer {
        app.change(Change::Pair { host })?;
    }
    let poller = Arc::clone(&app);
    std::thread::spawn(move || poller.poll());
    let camera = Arc::clone(&app);
    std::thread::spawn(move || camera.camera.run());
    println!("Snapmaker U1 dashboard: http://{}/dashboard", app.authority);
    // Keep status and settings responsive while a slow printer serves a camera frame.
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for request in server.incoming_requests() {
                    app.handle(request);
                }
            });
        }
    });
    Ok(())
}
