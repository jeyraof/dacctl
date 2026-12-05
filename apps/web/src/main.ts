import "./style.css";
import init, { Driver, hidVendorIds, identify, models, type Update } from "../wasm/dacctl_wasm.js";
import { type Control, createControl } from "./controls.ts";
import { type HidLink, WebHidLink } from "./link.ts";
import { MOCK_MODEL_IDS, MockHid8Link, type MockModel } from "./mock.ts";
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
  settings: byId("settings"),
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

// Protocol log

const LOG_LIMIT = 1000;
const logLines: string[] = [];

function appendLog({ time, kind, text }: LogEntry): void {
  const d = new Date(time);
  const stamp = `${d.toTimeString().slice(0, 8)}.${String(d.getMilliseconds()).padStart(3, "0")}`;
  const line = `${stamp}  ${kind.toUpperCase().padEnd(5)} ${text}`;
  logLines.push(line);
  const div = document.createElement("div");
  div.className = `log-${kind}`;
  div.textContent = line;
  ui.log.append(div);
  if (logLines.length > LOG_LIMIT) {
    logLines.shift();
    ui.log.firstElementChild?.remove();
  }
  ui.logCount.textContent = `(${logLines.length})`;
  ui.log.scrollTop = ui.log.scrollHeight;
}

function logInfo(kind: LogEntry["kind"], text: string): void {
  appendLog({ time: Date.now(), kind, text });
}

ui.logCopy.addEventListener("click", () => void navigator.clipboard.writeText(logLines.join("\n")));
ui.logClear.addEventListener("click", () => {
  logLines.length = 0;
  ui.log.replaceChildren();
  ui.logCount.textContent = "";
});

// Session lifecycle

function applyUpdates(updates: Update[]): void {
  if (!active) return;
  for (const update of updates) {
    if (update.type === "setting") active.controls.get(update.key)?.show(update.value);
    else ui.firmware.textContent = `Firmware ${update.version}`;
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
  const current: Active = { session, hid, controls };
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
  ui.intro.hidden = true;
  ui.device.hidden = false;
  ui.connect.hidden = true;
  ui.disconnect.hidden = false;
  setStatus(hid ? "Reading settings…" : "Reading settings… (simulated)", "busy");
  logInfo("info", `opened ${model.vendor} ${model.name}${hid ? "" : " (simulated)"}`);

  try {
    const unanswered = await session.init();
    if (active !== current) return;
    const suffix = hid ? "" : " (simulated)";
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
  }
}

async function stop(status = "Not connected"): Promise<void> {
  const current = active;
  if (!current) return;
  active = null;
  await current.session.close().catch(() => undefined);
  ui.device.hidden = true;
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
  ...Object.entries(MOCK_MODEL_IDS).flatMap(([mock, id], i) => [
    i > 0 ? " or " : "",
    Object.assign(document.createElement("a"), { href: `?demo=${mock}`, textContent: modelNames.get(id) ?? id }),
  ]),
  ".",
);

ui.disconnect.addEventListener("click", () => void stop());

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
  void start(new MockHid8Link(mock), MOCK_MODEL_IDS[mock], null);
} else if (hasHid) {
  // Reconnect to a device the user already granted access to.
  const picked = pickDevice(await navigator.hid.getDevices());
  if (picked) await connectHid(picked.device, picked.modelId);
}
