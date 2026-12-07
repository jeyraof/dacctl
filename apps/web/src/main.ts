import "./style.css";
import init, {
  Driver,
  hidFilters,
  identify,
  identifyUnsupported,
  type ModelInfo,
  models,
  type Update,
  unsupportedModels,
} from "../wasm/dacctl_wasm.js";
import { modelParams, track, unsupportedParams } from "./analytics.ts";
import { type Control, createControl } from "./controls.ts";
import { unsupportedText, warningText } from "./core-text.ts";
import { createDeviceList, deviceImage, verifiedMark } from "./devices.ts";
import { createEqPanel, EQ_PANEL_SETTINGS, type EqPanel } from "./eq.ts";
import { lang, t, tNodes } from "./i18n.ts";
import { setTip } from "./icons.ts";
import { type HidLink, WebHidLink } from "./link.ts";
import { demoName, findSimulator } from "./mocks/index.ts";
import { isPlainClick, startRouter } from "./router.ts";
import { createSite, modelPath } from "./routes.ts";
import { deviceTitle } from "./seo.ts";
import { type LogEntry, Session, SessionError } from "./session.ts";
import { setupShell } from "./shell.ts";
import { reportUrl } from "./site-config.ts";
import { type HidBlocker, hidBlocker, hidBlockerText } from "./support.ts";
import { simulatorHref, type ViewContext } from "./view.ts";

// The sidebar, language and theme buttons work while the wasm core is still loading.
const shell = setupShell();
await init();

function byId<T extends HTMLElement = HTMLElement>(id: string): T {
  const node = document.getElementById(id);
  if (!node) throw new Error(`#${id} is missing`);
  return node as T;
}

const ui = {
  connect: byId<HTMLButtonElement>("connect"),
  notice: byId("notice"),
  content: byId("content"),
  page: byId("page"),
  deviceList: byId("device-list"),
  device: byId("device"),
  deviceImage: byId<HTMLImageElement>("device-image"),
  deviceVendor: byId("device-vendor"),
  deviceNameRow: byId("device-name-row"),
  deviceName: byId("device-name"),
  unverified: byId("unverified"),
  reportLink: byId<HTMLAnchorElement>("report-link"),
  firmware: byId("firmware"),
  settings: byId("settings"),
  eqSlot: byId("eq-slot"),
  log: byId("log"),
  logBody: byId("log-body"),
  logToggle: byId<HTMLButtonElement>("log-toggle"),
  logActions: byId("log-actions"),
  logCount: byId("log-count"),
  logCopy: byId<HTMLButtonElement>("log-copy"),
  logClear: byId<HTMLButtonElement>("log-clear"),
  statusbar: byId("statusbar"),
};

const demo = new URLSearchParams(location.search).get("demo");
/** Why this page can't use WebHID (`null`: it can). Trying to connect then explains this instead. */
const blocker = hidBlocker({ isSecureContext, navigator, document });
const reducedMotion = matchMedia("(prefers-reduced-motion: reduce)");

interface Active {
  modelId: string;
  session: Session;
  /** `null` for a simulated device. */
  hid: HIDDevice | null;
  controls: Map<string, Control>;
  eq: EqPanel | null;
}

let active: Active | null = null;
let connecting = false;

let noticeText: string | null = null;
/** Flipped on each repeat of a notice, see `answerAttempt`. */
let noticeNudge = false;

function showNotice(text: string | null): void {
  noticeText = text;
  ui.notice.hidden = text === null;
  ui.notice.textContent = text ?? "";
}

function noticeInView(): boolean {
  const { top, bottom } = ui.notice.getBoundingClientRect();
  // The status bar is below the content, or stuck over its bottom on narrow screens.
  return top >= 0 && bottom <= ui.statusbar.getBoundingClientRect().top;
}

/**
 * Scrolls the notice into view unless all of it is showing (on narrow screens it sits below the sidebar),
 * and calls `then` once it is.
 */
function revealNotice(then: () => void): void {
  if (noticeInView()) return then();
  ui.notice.scrollIntoView({ block: "start", behavior: reducedMotion.matches ? "instant" : "smooth" });
  // A smooth scroll takes a few frames. Stop waiting after a while, in case it can't show all of it.
  const giveUp = performance.now() + 1500;
  const check = (): void => {
    if (noticeInView() || performance.now() > giveUp) then();
    else requestAnimationFrame(check);
  };
  check();
}

/**
 * Shows `text` in the notice in answer to something the user just tried, and scrolls it into view. If it
 * is showing already, its text gains or loses a trailing no-break space, since an alert whose text
 * doesn't change may not be read out again, and it flashes once in view (style.css; not with reduced
 * motion).
 */
function answerAttempt(text: string): void {
  const repeat = !ui.notice.hidden && noticeText === text;
  if (repeat) {
    noticeNudge = !noticeNudge;
    ui.notice.textContent = noticeNudge ? `${text}\u00a0` : text;
  } else {
    showNotice(text);
  }
  revealNotice(() => {
    if (!repeat || noticeText !== text) return;
    ui.notice.classList.remove("flash");
    void ui.notice.offsetWidth; // restarts the animation
    ui.notice.classList.add("flash");
  });
}

/** Answers an attempt to connect that can't work here. */
function explainBlocker(reason: HidBlocker): void {
  answerAttempt(hidBlockerText(reason).notice);
}

/** How WebHID refuses a page whose permissions policy disallows `hid`. */
function isSecurityError(error: unknown): boolean {
  return error instanceof DOMException && error.name === "SecurityError";
}

/** An error as the Protocol log shows it, in English. */
function message(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** An error as the notices show it: the runner's own in the page's language, the browser's as it words them. */
function uiMessage(error: unknown): string {
  if (!(error instanceof SessionError)) return message(error);
  return error.code === "noReply" ? t("error.noReply", { bytes: error.bytes }) : t("error.disconnected");
}

function hex4(n: number): string {
  return `0x${n.toString(16).toUpperCase().padStart(4, "0")}`;
}

const unsupported = unsupportedModels();
const site = createSite(models(), unsupported);
const view: ViewContext = { site, lang, image: deviceImage, demo: demoName };

const heroVerified = verifiedMark(true);
ui.deviceNameRow.append(heroVerified);
// How to report an unverified model, naming the log's buttons as they read.
const strong = (text: string) => Object.assign(document.createElement("strong"), { textContent: text });
byId("report-howto").replaceChildren(...tNodes("callout.howto", { log: strong(t("log.title")), copy: strong(t("log.copy")) }));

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

// The log lives in the status bar; whether it is open is remembered across visits.
const LOG_OPEN_KEY = "dacctl.logOpen";

let logOpen = false;

function showLog(open: boolean): void {
  logOpen = open;
  ui.logBody.hidden = !open;
  ui.logActions.hidden = !open;
  ui.logToggle.setAttribute("aria-expanded", String(open));
  if (open) ui.log.scrollTop = ui.log.scrollHeight;
  localStorage.setItem(LOG_OPEN_KEY, open ? "1" : "0");
}

showLog(localStorage.getItem(LOG_OPEN_KEY) === "1");
ui.logToggle.addEventListener("click", () => showLog(!logOpen));

// Session lifecycle

function applyUpdates(updates: Update[]): void {
  if (!active) return;
  for (const update of updates) {
    if (update.type === "setting") {
      active.controls.get(update.key)?.show(update.value);
      active.eq?.showSetting(update.key, update.value);
    }
    else if (update.type === "firmware") {
      ui.firmware.textContent = t("device.firmware", { version: update.version });
      deviceList.setFirmware(update.version);
    }
    else if (update.type === "warning") {
      logInfo("warn", update.text);
      showNotice(warningText(update.text));
    }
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
    showNotice(t("notice.setFailed", { error: uiMessage(error) }));
  } finally {
    if (active === current) {
      const value = current.session.driver.value(key);
      current.controls.get(key)?.show(value);
      current.eq?.showSetting(key, value);
      // A device whose driver reads nothing back after choosing a preset (TOPPING) shows the new preset's
      // EQ from what the driver already knows.
      if (key === "eq_preset") current.eq?.show(current.session.driver.eq());
    }
  }
}

async function start(link: HidLink, modelId: string, hid: HIDDevice | null): Promise<void> {
  const driver = new Driver(modelId);
  const model = driver.model;
  const controls = new Map<string, Control>();
  const session = new Session(link, driver, { onUpdates: applyUpdates, onLog: appendLog });
  // Devices that keep their own EQ presets get the EQ switch and preset choice in the EQ panel.
  const inEqPanel = new Set(model.eq?.devicePresets ? EQ_PANEL_SETTINGS : []);
  const setting = (key: string) => model.settings.find((s) => s.key === key);
  const eq = model.eq
    ? createEqPanel(
        model.eq,
        model.id,
        {
          apply: (value) => session.setEq(value),
          setSetting: (key, value) => change(key, value),
        },
        { enabled: setting("eq_enabled"), preset: setting("eq_preset") },
      )
    : null;
  const current: Active = { modelId: model.id, session, hid, controls, eq };
  active = current;

  const image = deviceImage(model.id);
  ui.deviceImage.hidden = image === undefined;
  ui.deviceImage.src = image ?? "";
  ui.deviceVendor.textContent = model.vendor;
  ui.deviceName.textContent = model.name;
  heroVerified.hidden = !model.verified;
  ui.unverified.hidden = model.verified;
  ui.reportLink.href = reportUrl(model.id);
  ui.firmware.textContent = "";
  deviceList.setActive(model.id, t(hid ? "device.connected" : "device.simulated"));
  ui.settings.replaceChildren(
    ...model.settings.filter((spec) => !inEqPanel.has(spec.key)).map((spec) => {
      const control = createControl(spec, (value) => void change(spec.key, value));
      control.show(undefined);
      controls.set(spec.key, control);
      return control.root;
    }),
  );
  ui.eqSlot.replaceChildren(...(eq ? [eq.root] : []));
  ui.page.hidden = true;
  ui.device.hidden = false;
  ui.connect.hidden = true;
  router.applyHead();
  // The start screen may have been scrolled far down; the device page starts at its top.
  ui.content.scrollTop = 0;
  logInfo("info", `opened ${model.vendor} ${model.name}${hid ? "" : " (simulated)"}`);
  if (!hid) track("dacctl_simulator_opened", modelParams(model));
  // Counted once per open, when the device shows "Connected" ("Re-read" calls readSettings on its own).
  if ((await readSettings(current)) && hid) {
    track("dacctl_device_connected", { ...modelParams(model), device_firmware: driver.firmware ?? "" });
  }
}

/**
 * Runs the driver's status queries and reports the outcome. Used on connect and by "Re-read". Resolves to
 * whether they finished with `current` still open.
 */
async function readSettings(current: Active): Promise<boolean> {
  deviceList.setActive(current.modelId, t("device.reading"));
  deviceList.reread.disabled = true;
  deviceList.reread.classList.add("spinning");
  try {
    const unanswered = await current.session.init();
    if (active !== current) return false;
    deviceList.setActive(current.modelId, t(current.hid ? "device.connected" : "device.simulated"));
    if (unanswered > 0) showNotice(t("notice.unanswered", { count: unanswered }));
    return true;
  } catch (error) {
    if (active !== current) return false;
    logInfo("error", message(error));
    await stop();
    showNotice(t("notice.lost", { error: uiMessage(error) }));
    return false;
  } finally {
    deviceList.reread.disabled = false;
    deviceList.reread.classList.remove("spinning");
  }
}

async function stop(): Promise<void> {
  const current = active;
  if (!current) return;
  active = null;
  await current.session.close().catch(() => undefined);
  ui.device.hidden = true;
  ui.eqSlot.replaceChildren();
  deviceList.setActive(null);
  ui.page.hidden = false;
  ui.connect.hidden = false;
  ui.content.scrollTop = 0;
  router.applyHead();
  logInfo("info", "closed");
}

// WebHID

/**
 * Picks the first supported device (of `onlyModel`, if given), preferring an interface that accepts
 * output reports.
 */
function pickDevice(
  devices: readonly HIDDevice[],
  onlyModel?: string,
): { device: HIDDevice; modelId: string } | null {
  const candidates = devices.flatMap((device) => {
    const modelId = identify(device.vendorId, device.productId, device.productName);
    return modelId && (onlyModel === undefined || modelId === onlyModel) ? [{ device, modelId }] : [];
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
  try {
    await start(await WebHidLink.open(device), modelId, device);
  } catch (error) {
    const reason = uiMessage(error);
    showNotice(
      device.productName
        ? t("notice.openFailed", { name: device.productName, error: reason })
        : t("notice.openFailedUnnamed", { error: reason }),
    );
  } finally {
    connecting = false;
  }
}

/**
 * Opens Chrome's device picker, showing every supported device or only those that may be `model`: its USB
 * ids, and the devices it is identified among by product string.
 */
async function requestDevice(model?: ModelInfo): Promise<void> {
  const filters: HIDDeviceFilter[] = model
    ? [...model.hidIds.map(({ vendorId, productId }) => ({ vendorId, productId })), ...model.nameFilters]
    : hidFilters();
  let devices: HIDDevice[];
  try {
    devices = await navigator.hid.requestDevice({ filters });
  } catch (error) {
    // A permissions policy that `hidBlocker` could not see.
    if (isSecurityError(error)) explainBlocker("blocked");
    else showNotice(t("notice.pickerFailed", { error: uiMessage(error) }));
    return;
  }
  if (devices.length === 0) return;
  const picked = pickDevice(devices);
  if (!picked) {
    // A model known not to work says why (the "Unsupported" list); any other is not supported yet.
    const known = devices.flatMap((device) => {
      const id = identifyUnsupported(device.vendorId, device.productId, device.productName);
      const model = unsupported.find((m) => m.id === id);
      return model ? [{ device, model }] : [];
    })[0];
    const d = known?.device ?? devices[0];
    track("dacctl_device_unsupported", unsupportedParams(d, known?.model.id));
    const what = t("notice.deviceIds", {
      name: d.productName || t("notice.unnamedDevice"),
      vid: hex4(d.vendorId),
      pid: hex4(d.productId),
    });
    showNotice(
      known
        ? t("notice.unsupported", { device: what, reason: unsupportedText(known.model).reason })
        : t("notice.unsupportedYet", { device: what }),
    );
    return;
  }
  await stop();
  await connectHid(picked.device, picked.modelId);
}

/**
 * A device picked in the sidebar: opens it if access was granted before, else asks for it. The open
 * device is closed only once another one is chosen. While simulating, switches to that simulator. Without
 * WebHID, says why it can't connect.
 */
async function openModel(model: ModelInfo): Promise<void> {
  if (active?.modelId === model.id || connecting) return;
  const simulatorPage = simulatorHref(view, model.id);
  if (active && !active.hid && simulatorPage) {
    location.assign(simulatorPage);
    return;
  }
  if (blocker) return explainBlocker(blocker);
  let devices: HIDDevice[];
  try {
    devices = await navigator.hid.getDevices();
  } catch (error) {
    if (!isSecurityError(error)) throw error;
    return explainBlocker("blocked");
  }
  const granted = pickDevice(devices, model.id);
  if (!granted) return requestDevice(model);
  await stop();
  await connectHid(granted.device, granted.modelId);
}

// Page setup

// Each row links to its model's page. While a device is open, a click switches to the clicked model as
// before (keeping the open one until another is chosen) instead of following the link.
const deviceList = createDeviceList({
  models: models(),
  unsupported,
  href: (model) => modelPath(site, model.id, lang),
  onPick: (model, event) => {
    if (!active || !isPlainClick(event)) return;
    event.preventDefault();
    void openModel(model);
  },
  reportUrl: reportUrl(),
});
ui.deviceList.replaceChildren(deviceList.root);

/** Connect device: Chrome's picker for every supported device. Without WebHID, says why it can't connect. */
function connectDevice(): void {
  if (blocker) explainBlocker(blocker);
  else void requestDevice();
}

const simulator = demo === null ? undefined : findSimulator(demo);

// The page at this address (home, a brand, a model), shown while no device is open. Its Connect buttons
// work as the sidebar's rows did: a model's opens that model, the home page's any supported device.
const router = startRouter({
  ctx: view,
  container: ui.page,
  scroller: ui.content,
  blocker: blocker && hidBlockerText(blocker),
  handlers: {
    onConnect: (model) => (model ? void openModel(model) : connectDevice()),
    onShowUnsupported: () => {
      shell.expandSidebar();
      deviceList.revealSection("unsupported");
    },
  },
  simulatedModel: simulator?.modelId ?? null,
  titleOverride: () => {
    const open = active && site.models.find((m) => m.id === active?.modelId);
    return open ? deviceTitle(open) : null;
  },
  onNavigate: () => shell.updateLanguageLink(),
});

// Switching the language loads this page in the other language: a device reconnects and is read again, a
// simulator restarts, and the log stays. Only EQ edits not applied yet would be lost, so the user is asked.
shell.guardLanguageSwitch(() => !active?.eq?.hasUnappliedEdits() || confirm(t("shell.langUnapplied")));

deviceList.disconnect.addEventListener("click", () => void stop());
deviceList.reread.addEventListener("click", () => {
  if (!active) return;
  showNotice(null);
  logInfo("info", "re-reading settings");
  void readSettings(active);
});

ui.notice.addEventListener("animationend", () => ui.notice.classList.remove("flash"));
// Without WebHID, Connect stays clickable but is marked unavailable, and says why on every click.
ui.connect.addEventListener("click", connectDevice);

if (blocker) {
  ui.connect.setAttribute("aria-disabled", "true");
  setTip(ui.connect, hidBlockerText(blocker).tip);
} else {
  navigator.hid.addEventListener("connect", ({ device }) => {
    const picked = active ? null : pickDevice([device]);
    if (picked) void connectHid(picked.device, picked.modelId);
  });
  navigator.hid.addEventListener("disconnect", ({ device }) => {
    if (active?.hid === device) {
      void stop();
    }
  });
}

if (simulator) {
  void start(simulator.create(), simulator.modelId, null);
} else if (!blocker) {
  // Reconnect to a device the user already granted access to. A SecurityError (a permissions policy that
  // `hidBlocker` could not see) is explained when the user tries to connect, not at load.
  const devices = await navigator.hid.getDevices().catch((error: unknown) => {
    if (isSecurityError(error)) return [];
    throw error;
  });
  const picked = pickDevice(devices);
  if (picked) await connectHid(picked.device, picked.modelId);
}
