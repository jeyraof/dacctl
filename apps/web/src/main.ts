import "./style.css";
import init, { Driver, hidVendorIds, identify, models, type Update } from "../wasm/dacctl_wasm.js";
import { type Control, createControl } from "./controls.ts";
import { createEqPanel, type EqPanel } from "./eq.ts";
import { type HidLink, WebHidLink } from "./link.ts";
import { createMock, MOCK_MODEL_IDS, type MockModel } from "./mock.ts";
import { type LogEntry, Session } from "./session.ts";

await init();

function byId<T extends HTMLElement = HTMLElement>(id: string): T {
  const node = document.getElementById(id);
  if (!node) throw new Error(`#${id} is missing`);
  return node as T;
}

const ui = {
  status: byId("status"),
  connect: byId<HTMLButtonElement>("connect"),
  disconnect: byId<HTMLButtonElement>("disconnect"),
  notice: byId("notice"),
  intro: byId("intro"),
  supported: byId("supported"),
  demoLinks: byId("demo-links"),
  device: byId("device"),
  deviceName: byId("device-name"),
  firmware: byId("firmware"),
  reread: byId<HTMLButtonElement>("reread"),
  settings: byId("settings"),
  eqSlot: byId("eq-slot"),
  log: byId("log"),
  logCount: byId("log-count"),
  logCopy: byId<HTMLButtonElement>("log-copy"),
  logClear: byId<HTMLButtonElement>("log-clear"),
};

interface Active {
  session: Session;
  /** `null` for a simulated device. */
  hid: HIDDevice | null;
  controls: Map<string, Control>;
  eq: EqPanel | null;
}

let active: Active | null = null;
let connecting = false;

type Tone = "idle" | "busy" | "ok" | "warn";

function setStatus(text: string, tone: Tone = "idle"): void {
  ui.status.textContent = text;
  ui.status.dataset.tone = tone;
}

function showNotice(text: string | null): void {
  ui.notice.hidden = text === null;
  ui.notice.textContent = text ?? "";
}

function message(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function hex4(n: number): string {
  return `0x${n.toString(16).toUpperCase().padStart(4, "0")}`;
}

// Protocol log. Kept in sessionStorage so a reload or reconnect does not lose the evidence.

const LOG_LIMIT = 1000;
const LOG_STORAGE_KEY = "dacctl.log";

interface LogLine {
  kind: LogEntry["kind"];
  text: string;
}

const logLines: LogLine[] = [];
let saveTimer: ReturnType<typeof setTimeout> | undefined;

function saveLog(): void {
  clearTimeout(saveTimer);
  saveTimer = undefined;
  try {
    sessionStorage.setItem(LOG_STORAGE_KEY, JSON.stringify(logLines));
  } catch {
    // Storage full or unavailable: the on-screen log still works.
  }
}

function pushLine(line: LogLine): void {
  logLines.push(line);
  const div = document.createElement("div");
  div.className = `log-${line.kind}`;
  div.textContent = line.text;
  ui.log.append(div);
  if (logLines.length > LOG_LIMIT) {
    logLines.shift();
    ui.log.firstElementChild?.remove();
  }
  ui.logCount.textContent = `(${logLines.length})`;
  ui.log.scrollTop = ui.log.scrollHeight;
  saveTimer ??= setTimeout(saveLog, 200);
}

function appendLog({ time, kind, text }: LogEntry): void {
  const d = new Date(time);
  const stamp = `${d.toTimeString().slice(0, 8)}.${String(d.getMilliseconds()).padStart(3, "0")}`;
  pushLine({ kind, text: `${stamp}  ${kind.toUpperCase().padEnd(5)} ${text}` });
}

function logInfo(kind: LogEntry["kind"], text: string): void {
  appendLog({ time: Date.now(), kind, text });
}

function restoreLog(): void {
  let saved: LogLine[] = [];
  try {
    saved = JSON.parse(sessionStorage.getItem(LOG_STORAGE_KEY) ?? "[]") as LogLine[];
  } catch {
    // Ignore a corrupt entry.
  }
  if (saved.length === 0) return;
  for (const line of saved) pushLine(line);
  logInfo("info", "page reloaded");
}

restoreLog();
addEventListener("pagehide", saveLog);
ui.logCopy.addEventListener("click", () => void navigator.clipboard.writeText(logLines.map((l) => l.text).join("\n")));
ui.logClear.addEventListener("click", () => {
  logLines.length = 0;
  ui.log.replaceChildren();
  ui.logCount.textContent = "";
  saveLog();
});

// Session lifecycle

function applyUpdates(updates: Update[]): void {
  if (!active) return;
  for (const update of updates) {
    if (update.type === "setting") active.controls.get(update.key)?.show(update.value);
    else if (update.type === "firmware") ui.firmware.textContent = `Firmware ${update.version}`;
    else active.eq?.show(active.session.driver.eq());
  }
}

async function change(key: string, value: number): Promise<void> {
  const current = active;
  if (!current) return;
  try {
    await current.session.set(key, value);
  } catch (error) {
    logInfo("error", `set ${key} = ${value}: ${message(error)}`);
    showNotice(`Could not change this setting: ${message(error)}`);
  } finally {
    if (active === current) current.controls.get(key)?.show(current.session.driver.value(key));
  }
}

async function start(link: HidLink, modelId: string, hid: HIDDevice | null): Promise<void> {
  const driver = new Driver(modelId);
  const model = driver.model;
  const controls = new Map<string, Control>();
  const session = new Session(link, driver, { onUpdates: applyUpdates, onLog: appendLog });
  const eq = model.eq ? createEqPanel(model.eq, model.id, { apply: (value) => session.setEq(value) }) : null;
  const current: Active = { session, hid, controls, eq };
  active = current;

  ui.deviceName.textContent = `${model.vendor} ${model.name}`;
  ui.firmware.textContent = "";
  ui.settings.replaceChildren(
    ...model.settings.map((spec) => {
      const control = createControl(spec, (value) => void change(spec.key, value));
      control.show(undefined);
      controls.set(spec.key, control);
      return control.root;
    }),
  );
  ui.eqSlot.replaceChildren(...(eq ? [eq.root] : []));
  ui.intro.hidden = true;
  ui.device.hidden = false;
  ui.connect.hidden = true;
  ui.disconnect.hidden = false;
  logInfo("info", `opened ${model.vendor} ${model.name}${hid ? "" : " (simulated)"}`);
  await readSettings(current);
}

/** Runs the driver's status queries and reports the outcome. Used on connect and by "Re-read". */
async function readSettings(current: Active): Promise<void> {
  const suffix = current.hid ? "" : " (simulated)";
  setStatus(`Reading settings…${suffix}`, "busy");
  ui.reread.disabled = true;
  try {
    const unanswered = await current.session.init();
    if (active !== current) return;
    if (unanswered > 0) {
      setStatus(`Connected${suffix}`, "warn");
      showNotice(
        `${unanswered} of the device's status queries got no reply. Settings that depend on them stay disabled. ` +
          "Reconnecting the device may help.",
      );
    } else {
      setStatus(`Connected${suffix}`, "ok");
    }
  } catch (error) {
    if (active !== current) return;
    logInfo("error", message(error));
    await stop("Connection lost");
    showNotice(`Lost the device while reading its settings: ${message(error)}`);
  } finally {
    ui.reread.disabled = false;
  }
}

async function stop(status = "Not connected"): Promise<void> {
  const current = active;
  if (!current) return;
  active = null;
  await current.session.close().catch(() => undefined);
  ui.device.hidden = true;
  ui.eqSlot.replaceChildren();
  ui.intro.hidden = false;
  ui.connect.hidden = false;
  ui.disconnect.hidden = true;
  setStatus(status);
  logInfo("info", "closed");
}

// WebHID

/** Picks the first supported device, preferring an interface that accepts output reports. */
function pickDevice(devices: readonly HIDDevice[]): { device: HIDDevice; modelId: string } | null {
  const candidates = devices.flatMap((device) => {
    const modelId = identify(device.vendorId, device.productId, device.productName);
    return modelId ? [{ device, modelId }] : [];
  });
  const writable = candidates.find(({ device }) =>
    device.collections.some((c) => (c.outputReports?.length ?? 0) > 0),
  );
  return writable ?? candidates[0] ?? null;
}

async function connectHid(device: HIDDevice, modelId: string): Promise<void> {
  if (active || connecting) return;
  connecting = true;
  showNotice(null);
  setStatus("Opening…", "busy");
  try {
    await start(await WebHidLink.open(device), modelId, device);
  } catch (error) {
    setStatus("Not connected");
    showNotice(
      `Could not open ${device.productName || "the device"}: ${message(error)}. ` +
        "Another tab or app (such as the vendor's web app) may be using it.",
    );
  } finally {
    connecting = false;
  }
}

async function requestDevice(): Promise<void> {
  let devices: HIDDevice[];
  try {
    devices = await navigator.hid.requestDevice({ filters: hidVendorIds().map((vendorId) => ({ vendorId })) });
  } catch (error) {
    showNotice(`Could not open the device picker: ${message(error)}`);
    return;
  }
  if (devices.length === 0) return;
  const picked = pickDevice(devices);
  if (!picked) {
    const d = devices[0];
    showNotice(
      `${d.productName || "This device"} (VID ${hex4(d.vendorId)}, PID ${hex4(d.productId)}) is not supported yet.`,
    );
    return;
  }
  await connectHid(picked.device, picked.modelId);
}

// Page setup

ui.supported.replaceChildren(
  ...models().map((m) => Object.assign(document.createElement("li"), { textContent: `${m.vendor} ${m.name}` })),
);

const modelNames = new Map(models().map((m) => [m.id, m.name]));
ui.demoLinks.append(
  "No device at hand? Try a simulated ",
  ...Object.entries(MOCK_MODEL_IDS).flatMap(([mock, id], i, all) => [
    i === 0 ? "" : i === all.length - 1 ? " or " : ", ",
    Object.assign(document.createElement("a"), { href: `?demo=${mock}`, textContent: modelNames.get(id) ?? id }),
  ]),
  ".",
);

ui.disconnect.addEventListener("click", () => void stop());
ui.reread.addEventListener("click", () => {
  if (!active) return;
  showNotice(null);
  logInfo("info", "re-reading settings");
  void readSettings(active);
});

const demo = new URLSearchParams(location.search).get("demo");
const hasHid = "hid" in navigator;

if (hasHid) {
  ui.connect.addEventListener("click", () => void requestDevice());
  navigator.hid.addEventListener("connect", ({ device }) => {
    const picked = active ? null : pickDevice([device]);
    if (picked) void connectHid(picked.device, picked.modelId);
  });
  navigator.hid.addEventListener("disconnect", ({ device }) => {
    if (active?.hid === device) {
      void stop("Device disconnected");
    }
  });
} else {
  ui.connect.disabled = true;
  showNotice("This browser cannot talk to USB HID devices. Open dacctl in Chrome or Edge on a desktop computer.");
}

if (demo && demo in MOCK_MODEL_IDS) {
  const mock = demo as MockModel;
  void start(createMock(mock), MOCK_MODEL_IDS[mock], null);
} else if (hasHid) {
  // Reconnect to a device the user already granted access to.
  const picked = pickDevice(await navigator.hid.getDevices());
  if (picked) await connectHid(picked.device, picked.modelId);
}
