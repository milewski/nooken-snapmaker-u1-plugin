//! Interpret only motion, positioning and slicer annotations. No command is executed.
use std::f32::consts::TAU;

const MAX_LINES: usize = 1_500_000;
pub(super) const LOGICAL_TOOLS: usize = 32;

#[derive(Clone, Copy)]
pub(super) struct Line {
    pub a: [f32; 2],
    pub b: [f32; 2],
    pub z: f32,
    pub height: f32,
    pub width: f32,
    pub tool: u8,
}

pub(super) fn parse(bytes: &[u8]) -> Option<Vec<Line>> {
    if bytes.contains(&0) || bytes.starts_with(b"PK") {
        return None;
    }
    let text = String::from_utf8_lossy(bytes);
    // When a slicer labels objects, ignore startup lines, prime towers and
    // purges outside those intervals. Still track every position change.
    let labelled = text.contains("\nEXCLUDE_OBJECT_START ");
    let mut inside =
        !labelled && !text.contains("\n;LAYER_CHANGE") && !text.contains("\n; CHANGE_LAYER");
    let (mut skip, mut wipe) = (false, false);
    let (mut relative, mut relative_e) = (false, false);
    let mut pos = [0.; 4]; // X Y Z E
    let mut known = [false; 2];
    let mut line = Line {
        a: [0.; 2],
        b: [0.; 2],
        z: 0.,
        height: 0.2,
        width: 0.45,
        tool: 0,
    };
    let mut lines = Vec::new();
    for raw in text.lines() {
        let raw = raw.trim();
        if let Some(note) = raw.strip_prefix(';') {
            let note = note.trim();
            if matches!(note, "LAYER_CHANGE" | "CHANGE_LAYER") && !labelled {
                inside = true;
            } else if matches!(note, "WIPE_START" | "WIPE_END") {
                wipe = note == "WIPE_START";
            } else if let Some((key, value)) = note.split_once(':') {
                match key {
                    "TYPE" | "FEATURE" => {
                        let feature = value.trim().to_ascii_lowercase();
                        skip = [
                            "brim", "skirt", "wipe", "prime", "support", "raft", "custom", "purge",
                        ]
                        .iter()
                        .any(|prefix| feature.starts_with(prefix));
                    }
                    "HEIGHT" | "WIDTH" => {
                        if let Ok(n) = value.trim().parse::<f32>()
                            && (0.01..=3.).contains(&n)
                        {
                            if key == "WIDTH" {
                                line.width = n
                            } else {
                                line.height = n
                            }
                        }
                    }
                    _ => {}
                }
            }
            continue;
        }
        let mut words = raw.split(';').next()?.split_ascii_whitespace();
        let Some(cmd) = words.next() else { continue };
        match cmd {
            "G90" => relative = false,
            "G91" => relative = true,
            "M82" => relative_e = false,
            "M83" => relative_e = true,
            "EXCLUDE_OBJECT_START" => inside = true,
            "EXCLUDE_OBJECT_END" => inside = false,
            cmd if cmd.starts_with('T') => {
                if let Ok(tool) = cmd[1..].parse::<u8>()
                    && usize::from(tool) < LOGICAL_TOOLS
                {
                    line.tool = tool;
                }
            }
            "G0" | "G1" | "G2" | "G3" | "G92" => {
                let start = pos;
                let ready = known == [true; 2];
                let mut ij = [0.; 2];
                for word in words {
                    let Some(i) = b"XYZEIJ".iter().position(|&c| c == word.as_bytes()[0]) else {
                        continue;
                    };
                    let n = word[1..].parse::<f32>().ok()?;
                    if !n.is_finite() || n.abs() > 1e7 {
                        return None;
                    }
                    if i >= 4 {
                        ij[i - 4] = n;
                    } else {
                        if i < 2 {
                            known[i] = true;
                        }
                        if cmd != "G92" && (relative || i == 3 && relative_e) {
                            pos[i] += n;
                        } else {
                            pos[i] = n;
                        }
                    }
                }
                if cmd == "G92" || !ready || pos[3] <= start[3] || !inside || skip || wipe {
                    continue;
                }
                if start[..3].iter().chain(&pos[..3]).any(|v| v.abs() > 1000.) {
                    return None;
                }
                line.a = [start[0], start[1]];
                line.b = [pos[0], pos[1]];
                line.z = pos[2];
                if matches!(cmd, "G2" | "G3") {
                    arc(&mut lines, line, ij, cmd == "G2")?;
                } else if line.a != line.b {
                    lines.push(line);
                }
                if lines.len() > MAX_LINES {
                    return None;
                }
            }
            _ => {}
        }
    }
    (!lines.is_empty()).then_some(lines)
}

fn arc(lines: &mut Vec<Line>, mut line: Line, [i, j]: [f32; 2], clockwise: bool) -> Option<()> {
    let (x, y) = (line.a[0] + i, line.a[1] + j);
    let radius = i.hypot(j);
    if !(0.001..=1000.).contains(&radius) {
        return None;
    }
    let end = line.b;
    let from = (-j).atan2(-i);
    let to = (end[1] - y).atan2(end[0] - x);
    let direction = if clockwise { -1. } else { 1. };
    let sweep = if end == line.a {
        TAU
    } else {
        ((to - from) * direction).rem_euclid(TAU)
    };
    let steps = (sweep * radius / 0.3).ceil().clamp(1., 1024.) as usize;
    for n in 1..=steps {
        let (sin, cos) = (from + sweep * direction * n as f32 / steps as f32).sin_cos();
        line.b = if n == steps {
            end
        } else {
            [x + radius * cos, y + radius * sin]
        };
        lines.push(line);
        line.a = line.b;
    }
    Some(())
}
