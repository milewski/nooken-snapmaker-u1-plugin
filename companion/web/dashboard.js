"use strict";

const $ = (id) => document.getElementById(id);
const integer = (value) => Number.isFinite(value) ? Math.round(value) : null;
const duration = (value) => {
  if (!Number.isFinite(value)) return "—";
  const seconds = Math.max(0, Math.round(value));
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor(seconds % 3600 / 60);
  return hours ? `${hours}h ${minutes}m` : `${minutes}m ${String(seconds % 60).padStart(2, "0")}s`;
};
const temperature = (reading) => {
  const current = integer(reading?.temperature);
  const target = integer(reading?.target);
  if (current === null) return "—";
  return target > 0 ? `${current} / ${target} °C` : `${current} °C`;
};
const cleanColor = (value) => {
  const hex = typeof value === "string" ? value.replace(/^#/, "") : "";
  return /^(?:[\da-f]{6}|[\da-f]{8})$/i.test(hex) ? `#${hex.slice(0, 6)}` : null;
};
const strings = (value) => Array.isArray(value) ? value.slice(0, 32)
  : typeof value === "string" ? value.split(/[;,]/, 32).map((part) => part.trim()) : [];

let hasReading = false;
let pairing = false;
let selected = null;
let thumbnailJob = "";
let camera = false;
let cameraTimer;
let catalog = "";

function renderTools(reading) {
  const tools = ["extruder", "extruder1", "extruder2", "extruder3"];
  const config = reading.filament ?? {};
  const materials = strings(reading.model?.materials);
  const fileColors = strings(reading.model?.colours);
  $("tools").replaceChildren(...tools.map((name, index) => {
    const active = reading.head?.extruder === name;
    const empty = config.filament_exist?.[index] === false;
    let material = config.filament_type?.[index];
    material = typeof material === "string" && !/^none$/i.test(material) ? material : "";
    const primary = cleanColor(config.filament_color_rgba?.[index]);
    const multi = config.filament_color_multi?.[index]?.colors;
    let colors = [];
    if (!empty && (material || primary?.toLowerCase() !== "#ffffff")) {
      colors = Array.isArray(multi) ? multi.slice(0, 4).map(cleanColor).filter(Boolean) : [];
      if (!colors.length && primary) colors.push(primary);
    }
    if (!empty && !material && !colors.length && active && ["printing", "paused"].includes(reading.state)) {
      const mapping = config.extruder_map_table;
      const mapped = Array.isArray(mapping)
        ? mapping.slice(0, 32).flatMap((tool, slot) => tool === index && (materials[slot] || fileColors[slot]) ? [slot] : [])
        : reading.filament ? [] : [index];
      if (mapped.length === 1) {
        material = materials[mapped[0]];
        const color = cleanColor(fileColors[mapped[0]]);
        if (color) colors.push(color);
      }
    }
    const card = document.createElement("article");
    const title = document.createElement("h3");
    const filament = document.createElement("p");
    const heat = document.createElement("p");
    const swatches = document.createElement("div");
    card.className = active ? "tool active" : "tool";
    title.textContent = `T${index}${active ? " · Active" : ""}`;
    filament.textContent = empty ? "Empty" : material || (config.filament_exist?.[index] === true ? "Loaded" : "Unknown filament");
    heat.textContent = temperature(reading.tools?.[index]);
    swatches.className = "swatches";
    for (const color of new Set(colors)) {
      const swatch = document.createElement("span");
      swatch.className = "swatch";
      swatch.style.backgroundColor = color;
      swatch.title = color;
      swatches.append(swatch);
    }
    card.append(title, filament, heat, swatches);
    return card;
  }));
}

function update(data) {
  const settings = data.preferences;
  const printer = $("printer");
  const nextCatalog = JSON.stringify(settings.hosts);
  $("saved").hidden = settings.hosts.length === 0;
  if (nextCatalog !== catalog) {
    catalog = nextCatalog;
    printer.replaceChildren(...settings.hosts.map((host) => new Option(host, host)));
  }
  printer.value = settings.selected ?? "";
  if (selected !== settings.selected) {
    selected = settings.selected;
    stopCamera();
  }
  $("suggestions").replaceChildren(...data.suggestions.map(({ host, name }) => new Option(name, host)));
  $("connection").dataset.state = data.connection;
  $("connection").textContent = {
    unpaired: "No printer paired", connecting: "Connecting", offline: "Printer offline", ready: "Printer connected",
  }[data.connection];
  const reading = data.reading;
  hasReading = Boolean(reading);
  $("readings").hidden = !reading;
  if (!reading) {
    if (camera) stopCamera();
    thumbnailJob = "";
    return;
  }
  const progress = integer(reading.progress == null ? null : reading.progress * 100);
  const printing = reading.state === "printing" || reading.state === "paused";
  const hasJob = Boolean(reading.file);
  $("job-name").textContent = reading.file || "No print selected";
  $("job-state").textContent = {
    printing: "Printing", paused: "Paused", complete: "Complete", error: "Print error",
    cancelled: "Cancelled", "not ready": "Printer starting",
  }[reading.state] ?? "Ready";
  $("progress").value = progress ?? 0;
  $("percent").textContent = progress === null || !hasJob ? "—" : `${progress}%`;
  $("layer").textContent = reading.layer == null || !hasJob ? "—"
    : `${reading.layer}${reading.layers > 0 ? ` / ${reading.layers}` : ""}`;
  $("elapsed").textContent = hasJob ? duration(reading.seconds) : "—";
  const estimate = reading.model?.estimated;
  const total = Number.isFinite(estimate) && estimate > 0 ? estimate
    : progress > 0 ? reading.seconds / (progress / 100) : null;
  $("remaining").textContent = printing && Number.isFinite(total) ? duration(total - reading.seconds) : "—";
  $("bed").textContent = temperature(reading.bed);
  $("speed").textContent = Number.isFinite(reading.speed) ? `${Math.round(reading.speed * 100)}%` : "—";
  const position = reading.head?.position?.slice(0, 3);
  $("position").textContent = position?.length === 3 && position.every(Number.isFinite)
    ? position.map((axis) => axis.toFixed(1)).join(" / ") : "—";
  const thumb = $("thumbnail");
  const job = reading.model?.thumbnail ? `${selected}/${reading.file}/${reading.seconds === 0}` : "";
  if (job !== thumbnailJob) {
    thumbnailJob = job;
    thumb.hidden = !job;
    if (job) thumb.src = `/thumbnail?v=${Date.now()}`;
  }
  renderTools(reading);
}

async function refresh() {
  if (pairing) return;
  try {
    const response = await fetch("/readings");
    if (!response.ok) throw new Error();
    const data = await response.json();
    if (pairing) return;
    update(data);
    if (!$("message").dataset.formError) showMessage(data.error ?? "");
  } catch {
    $("connection").textContent = "Companion offline";
    $("connection").dataset.state = "offline";
    $("readings").hidden = true;
    hasReading = false;
    stopCamera();
  }
}

function showMessage(message, formError = false) {
  const output = $("message");
  output.textContent = message;
  output.hidden = !message;
  output.dataset.formError = formError ? "yes" : "";
}

async function change(action, host) {
  const controls = [...document.querySelectorAll(".printers input, .printers button, .printers select")];
  controls.forEach((control) => { control.disabled = true; });
  pairing = true;
  try {
    const response = await fetch("/printers", {
      method: "POST", headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ action, host }),
    });
    const result = await response.json();
    showMessage(result.error ?? "", Boolean(result.error));
    if (response.ok && action === "pair") $("address").value = "";
  } catch {
    showMessage("Could not contact the companion.", true);
  } finally {
    pairing = false;
    controls.forEach((control) => { control.disabled = false; });
    await refresh();
  }
}

function nextFrame() {
  if (!camera || !hasReading || document.hidden) return;
  $("camera").src = `/camera?v=${Date.now()}`;
}

function stopCamera() {
  camera = false;
  clearTimeout(cameraTimer);
  $("camera").removeAttribute("src");
  $("camera").hidden = true;
  $("toggle-camera").textContent = "Start";
  $("toggle-camera").setAttribute("aria-pressed", "false");
  $("camera-message").textContent = "Camera paused";
  $("camera-message").hidden = false;
}

$("pair").addEventListener("submit", (event) => {
  event.preventDefault();
  change("pair", $("address").value);
});
$("printer").addEventListener("change", () => change("select", $("printer").value));
$("forget").addEventListener("click", () => change("forget", $("printer").value));
$("toggle-camera").addEventListener("click", () => {
  if (camera) {
    stopCamera();
    return;
  }
  camera = true;
  $("toggle-camera").textContent = "Pause";
  $("toggle-camera").setAttribute("aria-pressed", "true");
  $("camera-message").textContent = "Loading camera";
  nextFrame();
});
$("camera").addEventListener("load", () => {
  if (!camera) return;
  $("camera").hidden = false;
  $("camera-message").hidden = true;
  cameraTimer = setTimeout(nextFrame, 300);
});
$("camera").addEventListener("error", () => {
  if (!camera) return;
  $("camera").hidden = true;
  $("camera-message").hidden = false;
  $("camera-message").textContent = "No camera frame available";
  cameraTimer = setTimeout(nextFrame, 2000);
});
document.addEventListener("visibilitychange", () => {
  clearTimeout(cameraTimer);
  if (!document.hidden) nextFrame();
});

refresh();
setInterval(refresh, 2000);
