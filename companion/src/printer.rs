//! Optional read-only Moonraker adapter. Only the configured address is contacted.
//! No discovery scans, print commands or credential imports.
use serde_json::{Value, json};

use std::{
    fs,
    net::Ipv4Addr,
    path::{Path, PathBuf},
    time::Duration,
};

use url::Url;

pub fn known() -> Vec<Value> {
    let mut saved = vec![];

    if let Some(base) = dirs::config_dir() {
        for cfg in [
            "OrcaSlicer/OrcaSlicer.conf",
            "Snapmaker_Orca/Snapmaker_Orca.conf",
        ] {
            let Ok(text) = fs::read_to_string(base.join(cfg)) else {
                continue;
            };

            // Some versions append a non-JSON checksum. Read only the first value.
            let Some(Ok(cfg)) = serde_json::Deserializer::from_str(&text)
                .into_iter::<Value>()
                .next()
            else {
                continue;
            };

            let Some(entries) = cfg["local_machines"].as_object() else {
                continue;
            };

            for item in entries.values() {
                let (Some(host), Some(name)) = (item["dev_ip"].as_str(), item["dev_name"].as_str())
                else {
                    continue;
                };

                let label = name.to_ascii_lowercase();

                if !(label.contains("snapmaker u1")
                    || label.contains("klipper")
                    || label.contains("moonraker"))
                    || base_url(host).is_err()
                {
                    continue;
                }

                if !saved.iter().any(|i: &Value| i["host"] == host) {
                    saved.push(json!({"host":host,"name":name,"type":"moonraker"}));
                }
            }
        }
    }

    saved
}

pub(crate) fn base_url(input: &str) -> Result<Url, String> {
    let (ip, port) = input
        .trim()
        .split_once(':')
        .unwrap_or((input.trim(), "7125"));
    let ip: Ipv4Addr = ip
        .parse()
        .map_err(|_| "Use the printer’s LAN IPv4 address, with an optional port.")?;
    let port = port
        .parse::<u16>()
        .ok()
        .filter(|&p| p > 0)
        .ok_or("Use a valid printer port.")?;

    if !ip.is_private() && !ip.is_loopback() {
        return Err("Use a printer on your private network.".into());
    }

    Url::parse(&format!("http://{ip}:{port}/")).map_err(|e| e.to_string())
}

fn read(agent: &ureq::Agent, url: &Url, max: u64) -> Result<Vec<u8>, String> {
    let mut response = agent.get(url.as_str()).call().map_err(|err| match err {
        ureq::Error::StatusCode(401 | 403) => {
            "Printer access is restricted. Check the LAN settings on the printer."
        }
        _ => "Printer unavailable. Check its address and power, then retry.",
    })?;

    response
        .body_mut()
        .with_config()
        .limit(max)
        .read_to_vec()
        .map_err(|_| "Printer returned an unreadable response.".into())
}

fn get(agent: &ureq::Agent, url: &Url) -> Result<Value, String> {
    let raw = read(agent, url, 2 * 1024 * 1024)?;
    let mut msg: Value =
        serde_json::from_slice(&raw).map_err(|_| "Expected a Moonraker response.")?;

    if msg["result"].is_null() {
        return Err("The requested printer information is unavailable.".into());
    }

    Ok(msg["result"].take())
}

fn file_url(base: &Url, filename: &str, relative: &str) -> Option<Url> {
    let dir = filename.rsplit_once('/').map_or("", |(s, _)| s);
    let mut url = base.join("server/files/gcodes").ok()?;

    {
        let mut path = url.path_segments_mut().ok()?;

        for segment in dir.split('/').chain(relative.split('/')) {
            if segment.is_empty() || segment == "." {
                continue;
            }

            if segment == ".."
                || segment.contains([':', '\\', '\0'])
                || segment.chars().any(char::is_control)
            {
                return None;
            }

            path.push(segment);
        }
    }

    Some(url)
}

fn preview(
    agent: &ureq::Agent,
    base: &Url,
    dir: &Path,
    name: &str,
    meta: &Value,
    key: &str,
) -> Option<PathBuf> {
    let images = meta["thumbnails"].as_array()?;
    let best = images
        .iter()
        .filter(|i| i["width"].as_u64().is_some_and(|n| n <= 1024))
        .max_by_key(|i| i["width"].as_u64())?;
    let url = file_url(base, name, best["relative_path"].as_str()?)?;
    let path = dir.join(format!("{key}.png"));

    if path.exists() {
        return Some(path);
    }

    let raw = read(agent, &url, 4 * 1024 * 1024).ok()?;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(&raw))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();

    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits);

    let bitmap = reader.decode().ok()?;
    let temp = dir.join(format!("{key}.part"));

    bitmap
        .thumbnail(640, 640)
        .save_with_format(&temp, image::ImageFormat::Png)
        .ok()?;
    fs::rename(temp, &path).ok()?;
    Some(path)
}

fn metadata(agent: &ureq::Agent, base: &Url, dir: &Path, name: &str, job: &str) -> Option<Value> {
    let key = blake3::hash(format!("{base}\n{name}\n{job}").as_bytes())
        .to_hex()
        .to_string();
    let path = dir.join(format!("{key}.json"));

    if path.exists()
        && let Ok(txt) = fs::read(&path)
        && let Ok(val) = serde_json::from_slice::<Value>(&txt)
    {
        return Some(val);
    }

    let mut url = base.join("server/files/metadata").ok()?;

    url.query_pairs_mut().append_pair("filename", name);

    let meta = get(agent, &url).ok()?;

    fs::create_dir_all(dir).ok()?;

    let image = preview(agent, base, dir, name, &meta, &key);

    let clean = json!({"image":image,"estimated":meta["estimated_time"],"height":meta["object_height"],
        "materials":meta["filament_type"],"layer_height":meta["layer_height"],"colours":meta["filament_colour"]});

    if image.is_some() || meta["thumbnails"].as_array().is_none_or(Vec::is_empty) {
        let _ = fs::write(path, clean.to_string());
    }

    Some(clean)
}

fn client() -> ureq::Agent {
    client_with_timeout(Duration::from_millis(2600))
}

fn client_with_timeout(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .proxy(None)
        .max_redirects(0)
        .build()
        .into()
}

pub fn gcode(host: &str, file: &str) -> Option<Vec<u8>> {
    let base = base_url(host).ok()?;
    let url = file_url(&base, "", file)?;
    read(
        &client_with_timeout(Duration::from_secs(20)),
        &url,
        64 * 1024 * 1024,
    )
    .ok()
}

pub fn camera(host: &str) -> Result<Vec<u8>, String> {
    let url = base_url(host)?
        .join("server/files/camera/monitor.jpg")
        .map_err(|err| err.to_string())?;
    let bytes = read(&client(), &url, 4 * 1024 * 1024)?;
    if !bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return Err("The printer did not return a camera image.".into());
    }
    Ok(bytes)
}

pub fn monitor_frame(jpeg: &[u8]) -> Option<Vec<u8>> {
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(jpeg), image::ImageFormat::Jpeg);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(2160);
    limits.max_alloc = Some(48 * 1024 * 1024);
    reader.limits(limits);
    let frame = reader.decode().ok()?.thumbnail(1024, 768);
    let mut png = std::io::Cursor::new(Vec::new());
    frame.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

pub fn motion(host: &str) -> Result<Value, String> {
    let url = base_url(host)?
        .join(concat!(
            "printer/objects/query?print_stats=state,info&toolhead=position,extruder",
            "&motion_report=live_position&virtual_sdcard=progress",
        ))
        .map_err(|error| error.to_string())?;
    let data = get(&client_with_timeout(Duration::from_millis(750)), &url)?;
    let status = &data["status"];
    if !status["toolhead"].is_object() {
        return Err("The printer did not report a toolhead position.".into());
    }
    let print = &status["print_stats"];
    let progress = status["virtual_sdcard"]["progress"]
        .as_f64()
        .map(|n| n.clamp(0., 1.));
    Ok(
        json!({"state": print["state"], "layer": print["info"]["current_layer"],
        "layers": print["info"]["total_layer"], "progress": progress,
        "head": status["toolhead"], "motion": status["motion_report"]}),
    )
}

fn job_id(data: &Value, state: &Value, file: &str, previous: Option<&Value>) -> String {
    let working = |value: &Value| matches!(value.as_str(), Some("printing" | "paused"));
    let total = state["total_duration"].as_f64().unwrap_or_default();
    if let Some(previous) = previous
        && previous["source"] == file
        && previous["job_duration"]
            .as_f64()
            .is_some_and(|duration| total + 1. >= duration)
        && (!working(&state["state"]) || working(&previous["job_state"]))
        && let Some(job) = previous["job"].as_str()
    {
        return job.to_owned();
    }
    let start = if working(&state["state"]) {
        ((data["eventtime"].as_f64().unwrap_or_default() - total) / 60.).round()
    } else {
        total.round()
    };
    start.to_string()
}

pub fn query(root: &Path, host: &str, previous: Option<&Value>) -> Result<Value, String> {
    let base = base_url(host)?;
    let agent = client();
    let url = base
        .join(concat!(
            "printer/objects/query?webhooks=state&print_stats&virtual_sdcard=progress",
            "&heater_bed=temperature,target&extruder=temperature,target&extruder1=temperature,target",
            "&extruder2=temperature,target&extruder3=temperature,target&toolhead=position,extruder",
            "&gcode_move=speed_factor&motion_report=live_position",
            "&print_task_config=filament_exist,filament_type,filament_color_rgba,filament_color_multi,extruder_map_table",
        ))
        .map_err(|e| e.to_string())?;
    let data = get(&agent, &url)?;
    let s = &data["status"];

    if !s.is_object() {
        return Err("This host did not report printer status.".into());
    }

    let p = &s["print_stats"];
    let file = p["filename"].as_str().unwrap_or("");
    let seconds = p["print_duration"].as_f64();

    let job = job_id(&data, p, file, previous);

    let meta = if file.is_empty() {
        None
    } else {
        metadata(&agent, &base, &root.join("Preview/Prints"), file, &job)
    };

    let state = if s["webhooks"]["state"] != "ready" {
        "not ready"
    } else {
        p["state"].as_str().unwrap_or("standby")
    };

    let hotends = ["extruder", "extruder1", "extruder2", "extruder3"].map(|name| &s[name]);

    Ok(
        json!({"host":host,"state":state, "progress":s["virtual_sdcard"]["progress"].as_f64().map(|n| n.clamp(0.,1.)),
        "source":file,"job":job,"job_state":p["state"],"job_duration":p["total_duration"],
        "file":file.split('/').next_back().unwrap_or(""),"seconds":seconds,"layer":p["info"]["current_layer"],"layers":p["info"]["total_layer"],
        "bed":s["heater_bed"],"tools":hotends,"head":s["toolhead"],"motion":s["motion_report"],"speed":s["gcode_move"]["speed_factor"],"model":meta,
        "filament":s["print_task_config"]}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_stays_current_after_landing_on_complete_but_resets_for_a_reprint() {
        let data = json!({"eventtime": 500.});
        let prior = json!({"job": "one", "source": "synthetic.gcode", "job_state": "printing", "job_duration": 30.});
        let complete = json!({"state": "complete", "total_duration": 44.});
        assert_eq!(
            job_id(&data, &complete, "synthetic.gcode", Some(&prior)),
            "one"
        );
        let restart = json!({"state": "printing", "total_duration": 2.});
        assert_ne!(
            job_id(&data, &restart, "synthetic.gcode", Some(&prior)),
            "one"
        );
    }

    #[test]
    fn documented_endpoints_only() {
        assert!(base_url("192.168.1.7:7125").is_ok());

        for raw in [
            "192.168.1.7/file",
            "https://192.168.1.7",
            "example.org",
            "user@10.0.0.1",
            "10.0.0.2:0",
        ] {
            assert!(base_url(raw).is_err())
        }

        let url = base_url("10.1.1.4").unwrap();

        assert!(file_url(&url, "path/name", "../secrets").is_none());
        assert!(file_url(&url, "", "folder/../outside.gcode").is_none());
        assert_eq!(
            file_url(&url, "", "parts/A #1.gcode").unwrap().path(),
            "/server/files/gcodes/parts/A%20%231.gcode"
        );

        assert_eq!(
            file_url(&url, "folder/name.gcode", ".thumbs/April 2.png")
                .unwrap()
                .path(),
            "/server/files/gcodes/folder/.thumbs/April%202.png"
        );
    }

    #[test]
    #[ignore = "Requires a locally configured Moonraker printer. Read only."]
    fn live_status() {
        let dir = tempfile::tempdir().unwrap();
        let prefs = known();
        let host = prefs[0]["host"].as_str().unwrap();
        let s = query(dir.path(), host, None).unwrap();

        println!(
            "Status {}, progress {}, layer {}/{}, {} hotends, preview {}",
            s["state"],
            s["progress"],
            s["layer"],
            s["layers"],
            s["tools"].as_array().unwrap().len(),
            s["model"]["image"].is_string()
        );

        assert!(s["bed"]["temperature"].is_number());

        if s["state"] == "printing" {
            assert!(
                s["model"]["image"]
                    .as_str()
                    .is_some_and(|path| Path::new(path).is_file())
            );
        }
    }
}
