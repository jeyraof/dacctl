import "./style.css";
import init, {
  Driver,
  hidFilters,
  identify,
  identifyUnsupported,
  type ModelInfo,
  models,
  type Reconnect,
  type Update,
  unsupportedModels,
} from "../wasm/dacctl_wasm.js";
import { modelParams, track, unsupportedParams } from "./analytics.ts";
import {
  after,
  chosenLine,
  connectErrorNotice,
  connectFailedNotice,
  count,
  deviceText,
  errorText,
  hex4,
  noDeviceNotice,
  openFailedNotice,
} from "./connect-text.ts";
import { type ActionControl, type Control, createAction, createControl, reasonSentence, sharedReason } from "./controls.ts";
import { actionLabel, choiceLabel, confirmText, coreText, sectionLabel, unsupportedText, warningText } from "./core-text.ts";
import { createDeviceList, deviceImage, verifiedMark } from "./devices.ts";
import { createEqPanel, EQ_PANEL_SETTINGS, type EqPanel, eqPanelActions } from "./eq.ts";
import { lang, t, tNodes } from "./i18n.ts";
import { setTip } from "./icons.ts";
import { type HidLink, WebHidLink } from "./link.ts";
import { demoName, findSimulator } from "./mocks/index.ts";
import { environmentLine, platformDetails, platformOf } from "./platform.ts";
import { ExpectedReconnect, sameHidDevice } from "./reconnect.ts";
import { isPlainClick, startRouter } from "./router.ts";
import { createSite, modelPath } from "./routes.ts";
import { deviceTitle } from "./seo.ts";
import { type LogEntry, Session, SessionError } from "./session.ts";
import { setupShell } from "./shell.ts";
import { reportUrl } from "./site-config.ts";
import { type HidBlocker, hidBlocker, hidBlockerLog, hidBlockerText } from "./support.ts";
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
/**
 * The browser and system, only to word explanations and for the Protocol log (platform.ts). `details` adds
 * the full versions, asked for now so they are there by the first attempt to connect.
 */
const platform = platformOf(navigator);
const details = platformDetails(navigator);
/** Why this page can't use WebHID (`null`: it can). Trying to connect then explains this instead. */
const blocker = hidBlocker({ isSecureContext, navigator, document, android: platform.android });
const reducedMotion = matchMedia("(prefers-reduced-motion: reduce)");

interface Active {
  modelId: string;
  session: Session;
  link: HidLink;
  /** `null` for a simulated device. */
  hid: HIDDevice | null;
  controls: Map<string, Control>;
  actions: Map<string, ActionControl>;
  eq: EqPanel | null;
}

let active: Active | null = null;
let connecting = false;

/**
 * A change after which the open device drops off USB and comes back (`Driver.reconnectAfter`, a TOPPING DX1 II
 * waking from standby): the device is followed by its USB ids and product string (a WebHID device) or by its
 * link (a simulator, `HidLink.onPresence`).
 */
let reconnecting: ExpectedReconnect<HIDDevice | HidLink> | null = null;

const isHid = (device: HIDDevice | HidLink): device is HIDDevice => "productName" in device;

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

/**
 * An error as the notices show it: the runner's own in the page's language, the browser's as it words them
 * (by its name, if it has no words).
 */
function uiMessage(error: unknown): string {
  if (error instanceof SessionError) {
    return error.code === "noReply" ? t("error.noReply", { bytes: error.bytes }) : t("error.disconnected");
  }
  return error instanceof Error && !error.message ? error.name : message(error);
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

/**
 * Why most of the settings are locked at once (`sharedReason`: standby, busy, still connecting, reconnecting),
 * said once above them and kept in view, instead of in every card.
 */
const lockStatus = Object.assign(document.createElement("p"), { className: "notice lock-status", hidden: true });
lockStatus.setAttribute("role", "status");
ui.settings.before(lockStatus);

function showLockStatus(text: string | null): void {
  lockStatus.hidden = text === null;
  lockStatus.textContent = text ?? "";
}

/**
 * Greys out what the device would not take now (`Driver.unavailable` and its kin), as the official apps do:
 * after every update and every change, since any of them can change what is locked. A reason most controls
 * share goes in the line above them; the others show in their cards.
 */
function refreshLocks(current: Active): void {
  const driver = current.session.driver;
  const controls = [...current.controls].map(([key, control]) => ({ key, control, reason: driver.unavailable(key) }));
  const actions = [...current.actions].map(([key, action]) => ({ action, reason: driver.actionUnavailable(key) }));
  const shared = sharedReason([...controls, ...actions].map((c) => c.reason));
  const text = (reason: string | undefined) => (reason === undefined ? undefined : coreText(reason));
  for (const { key, control, reason } of controls) {
    control.lock(text(reason), (value) => driver.choiceUnavailable(key, value), reason !== shared);
  }
  for (const { action, reason } of actions) action.lock(text(reason), reason !== shared);
  // While it reconnects, the line says so (`showReconnecting`).
  if (!ui.device.classList.contains("reconnecting")) showLockStatus(shared === undefined ? null : reasonSentence(coreText(shared)));
}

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
  refreshLocks(active);
}

/** A volume rise worth a question first: more than 10 dB, or a tenth of the range for volumes not in dB. */
function volumeJump(current: Active, key: string, value: number): string | null {
  if (key !== "volume") return null;
  const spec = current.session.driver.model.settings.find((s) => s.key === key);
  const now = current.session.driver.value(key);
  if (!spec || spec.kind.type !== "range" || now === undefined) return null;
  const limit = spec.unit.symbol === "dB" ? 10 * 10 ** spec.unit.decimals : (spec.kind.max - spec.kind.min) / 10;
  if (value - now <= limit) return null;
  const shown = (v: number) => `${Number((v / 10 ** spec.unit.decimals).toFixed(spec.unit.decimals))}${spec.unit.symbol ? ` ${spec.unit.symbol}` : ""}`;
  return t("setting.volumeJump", { from: shown(now), to: shown(value) });
}

/** Asks before a risky change: the core's confirmation (with its official warning), or a big volume rise. */
function confirmed(current: Active, key: string, value: number): boolean {
  const ask = current.session.driver.confirmation(key, value);
  if (ask) {
    const spec = current.session.driver.model.settings.find((s) => s.key === key);
    const choice = spec?.kind.type === "choice" ? spec.kind.choices.find((c) => c.value === value) : undefined;
    const text = confirmText(ask, choice ? choiceLabel(key, choice) : "");
    if (!confirm(`${text.title}\n\n${text.body}`)) return false;
  }
  const jump = volumeJump(current, key, value);
  return jump === null || confirm(jump);
}

/** Whether an error says the device went away (the runner's, or WebHID's). */
function isDisconnect(error: unknown): boolean {
  if (error instanceof SessionError) return error.code === "disconnected";
  return (error instanceof DOMException && error.name === "NotFoundError") || /disconnected/i.test(message(error));
}

/** The page of a device that dropped off USB as expected: locked and marked while it is waited for. */
function showReconnecting(on: boolean): void {
  ui.device.classList.toggle("reconnecting", on);
  ui.settings.inert = on;
  ui.eqSlot.inert = on;
  if (on) showLockStatus(t("device.reconnecting"));
}

/**
 * Expects `current` to drop off USB after `what` and come back (`reconnect`): its page stays, locked, with a
 * notice, and the same device is opened and read again when it is back. Returns the watch, to cancel if the
 * change is not sent.
 */
function expectReconnect(current: Active, reconnect: Reconnect, what: string): ExpectedReconnect<HIDDevice | HidLink> {
  reconnecting?.cancel();
  const name = `${current.session.driver.model.vendor} ${current.session.driver.model.name}`;
  logInfo("info", `${what}: the device may drop off USB and come back`);
  const watch = new ExpectedReconnect<HIDDevice | HidLink>(current.hid ?? current.link, reconnect, {
    same: (a, b) => a === b || (isHid(a) && isHid(b) && sameHidDevice(a, b)),
    dropped: () => {
      if (active !== current) return;
      void current.session.close().catch(() => undefined);
      showReconnecting(true);
      deviceList.setActive(current.modelId, t("device.reconnecting"));
      // It answers the change just made, so it is scrolled into view (on narrow screens it is above the page).
      answerAttempt(t("notice.reconnecting", { name }));
    },
    open: async (device) => {
      const hid = isHid(device) ? device : null;
      const link = hid ? await WebHidLink.open(hid) : (device as HidLink);
      if (active !== current) {
        if (hid) await link.close();
        throw new Error("another device was opened meanwhile");
      }
      // Renders the page again and reads the device as on any connect.
      start(link, current.modelId, hid).catch((error: unknown) => logInfo("error", `reconnect: ${message(error)}`));
    },
    back: () => {
      if (reconnecting === watch) reconnecting = null;
      showNotice(null);
    },
    failed: () => {
      if (reconnecting === watch) reconnecting = null;
      void stop().then(() => showNotice(t("notice.reconnectFailed", { name, seconds: Math.round(reconnect.timeoutMs / 1000) })));
    },
    log: (text) => logInfo("info", text),
  });
  reconnecting = watch;
  return watch;
}

/**
 * A simulator's link says when it drops off USB and comes back (`HidLink.onPresence`), as `navigator.hid`'s
 * events do for a real device. Followed once per link, across its sessions.
 */
const presenceFollowed = new WeakSet<HidLink>();

function followPresence(link: HidLink): void {
  if (!link.onPresence || presenceFollowed.has(link)) return;
  presenceFollowed.add(link);
  link.onPresence((present) => {
    if (present) {
      reconnecting?.connected(link);
    } else if (!reconnecting?.disconnected(link) && active?.link === link) {
      void stop();
    }
  });
}

async function change(key: string, value: number): Promise<void> {
  const current = active;
  if (!current) return;
  if (!confirmed(current, key, value)) {
    current.controls.get(key)?.show(current.session.driver.value(key));
    return;
  }
  // Asked before the change, which may change the answer.
  const reconnect = current.session.driver.reconnectAfter(key, value);
  const watch = reconnect ? expectReconnect(current, reconnect, `set ${key} = ${value}`) : null;
  try {
    await current.session.set(key, value);
  } catch (error) {
    if (watch && (watch.waiting || isDisconnect(error))) {
      logInfo("info", `set ${key} = ${value}: ${message(error)} (expected: the device restarts its USB connection)`);
      return;
    }
    watch?.cancel();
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
      // TOPPING PEQ: choosing a preset can turn the EQ on (the official selector, `EqEditing.presetTurnsOn`); the driver
      // takes that as known, so the panel reads it here.
      if (key === "eq_preset") current.eq?.showSetting("eq_enabled", current.session.driver.value("eq_enabled"));
      refreshLocks(current);
    }
  }
}

/** Runs one of the device's actions, asking first when it has a confirmation. */
async function act(key: string, value: number): Promise<void> {
  const current = active;
  if (!current) return;
  const driver = current.session.driver;
  const spec = driver.actions().find((a) => a.key === key);
  const ask = driver.actionConfirmation(key, value);
  if (spec && ask) {
    const choice = spec.choices.find((c) => c.value === value);
    const text = confirmText(ask, choice ? choiceLabel(key, choice) : actionLabel(spec));
    if (!confirm(`${text.title}\n\n${text.body}`)) return;
  }
  const watch = spec?.after === "reconnect" && spec.reconnect ? expectReconnect(current, spec.reconnect, `act ${key} = ${value}`) : null;
  try {
    await current.session.act(key, value);
    if (spec?.after === "reread" && active === current) await readSettings(current);
  } catch (error) {
    if (watch && (watch.waiting || isDisconnect(error))) {
      logInfo("info", `act ${key} = ${value}: ${message(error)} (expected: the device restarts its USB connection)`);
      return;
    }
    watch?.cancel();
    logInfo("error", `act ${key} = ${value}: ${message(error)}`);
    showNotice(t("notice.actionFailed", { error: uiMessage(error) }));
  } finally {
    if (active === current) refreshLocks(current);
  }
}

/**
 * The settings (but those in the EQ panel) and actions as controls: in the driver's sections (the official
 * app's groups and order), each under its title, then any setting no section names; or one grid.
 */
function settingsView(current: Active, inEqPanel: ReadonlySet<string>): HTMLElement[] {
  const { driver } = current.session;
  const model = driver.model;
  const control = (key: string) => {
    const spec = model.settings.find((s) => s.key === key);
    if (!spec || inEqPanel.has(key)) return null;
    // −/+ buttons for ranges the device steps unevenly (`Driver.step`).
    const steps = spec.kind.type === "range" && driver.step(spec.key, spec.kind.min, true) !== undefined;
    const made = createControl(
      spec,
      (value) => void change(spec.key, value),
      steps ? { step: (value, up) => driver.step(spec.key, value, up) } : {},
    );
    made.show(undefined);
    current.controls.set(spec.key, made);
    return made.root;
  };
  const actions = driver.actions();
  const action = (key: string) => {
    const spec = actions.find((a) => a.key === key);
    if (!spec) return null;
    const made = createAction(spec, (value) => void act(spec.key, value));
    current.actions.set(spec.key, made);
    return made.root;
  };
  const grid = (children: (HTMLElement | null)[]) => {
    const node = document.createElement("div");
    node.className = "settings";
    node.append(...children.filter((c): c is HTMLElement => c !== null));
    return node;
  };
  const sections = driver.sections();
  if (sections.length === 0) return [grid(model.settings.map((s) => control(s.key)))];
  const out = sections.map((section) => {
    const node = document.createElement("section");
    node.className = "settings-section";
    node.dataset.section = section.key;
    const title = document.createElement("h2");
    title.className = "settings-section-title";
    title.textContent = sectionLabel(section);
    node.append(title);
    if (section.note) {
      const note = document.createElement("p");
      note.className = "settings-section-note muted";
      note.textContent = coreText(section.note);
      node.append(note);
    }
    node.append(grid(section.items.map((item) => (item.type === "setting" ? control(item.key) : action(item.key)))));
    return node;
  });
  const rest = model.settings.filter((s) => !current.controls.has(s.key) && !inEqPanel.has(s.key)).map((s) => control(s.key));
  if (rest.length > 0) out.push(grid(rest));
  return out;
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
          presetName: (preset) => driver.eqPresetName(preset),
          renamePreset: ((max) =>
            max === undefined ? undefined : { max, rename: (preset: number, name: string) => session.renameEqPreset(preset, name) })(driver.eqPresetNameMax()),
          createPreset: driver.createsEqPresets()
            ? { unavailable: () => driver.createEqPresetUnavailable(), create: () => session.createEqPreset() }
            : undefined,
          // TOPPING PEQ: two channels, writes as the user edits, deleting a preset.
          ...eqPanelActions(session),
        },
        { enabled: setting("eq_enabled"), preset: setting("eq_preset") },
      )
    : null;
  const current: Active = { modelId: model.id, session, link, hid, controls, actions: new Map(), eq };
  active = current;
  showReconnecting(false);
  if (!hid) followPresence(link);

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
  ui.settings.replaceChildren(...settingsView(current, inEqPanel));
  refreshLocks(current);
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
  reconnecting?.cancel();
  reconnecting = null;
  const current = active;
  if (!current) return;
  active = null;
  showReconnecting(false);
  showLockStatus(null);
  // TOPPING PEQ: an EQ written as the user edits stores what is still waiting, as its official editor does on leaving.
  await current.eq?.flush().catch(() => undefined);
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

/**
 * Opens `device` as `modelId`. If it can't be opened, says so in the notice, revealing it when this
 * `answers` something the user just tried (not for a reconnect at load or a device plugged in).
 */
async function connectHid(device: HIDDevice, modelId: string, answers = false): Promise<void> {
  if (active || connecting) return;
  connecting = true;
  showNotice(null);
  try {
    await start(await WebHidLink.open(device), modelId, device);
  } catch (error) {
    logInfo("error", `could not open ${deviceText(device)}: ${errorText(error)}`);
    const text = openFailedNotice(device.productName, uiMessage(error));
    if (answers) answerAttempt(text);
    else showNotice(text);
  } finally {
    connecting = false;
  }
}

// Each attempt to connect ends with a device opened, a notice, or at least its lines in the Protocol log,
// which records every step (in English, like the rest of the log, and never sent anywhere). A browser whose
// WebHID doesn't work may fail at any of them, or return from the picker at once without showing it, as
// Chrome 158 did on a Galaxy Z Fold7 with Android 17.

let environmentLogged: Promise<void> | undefined;

/** Logs the browser and system once per page load, before the first attempt's own lines. */
function logEnvironment(): Promise<void> {
  environmentLogged ??= details.then((info) => logInfo("info", environmentLine(info)));
  return environmentLogged;
}

/** Logs the start of an attempt, after the environment line. */
async function logAttempt(text: string): Promise<void> {
  await logEnvironment();
  logInfo("info", text);
}

/**
 * Runs an attempt the user started. Its steps explain their own failures; anything else it throws is
 * logged and shown too, rather than lost as an unhandled rejection.
 */
function attempt(run: () => Promise<void>): void {
  run().catch((error: unknown) => {
    logInfo("error", `connect failed: ${errorText(error)}`);
    answerAttempt(connectFailedNotice(uiMessage(error)));
  });
}

/**
 * `step` of an attempt rejected (`elapsedMs` after it was called, if timed): logged with the error's name,
 * and explained in the notice.
 */
async function stepFailed(step: "getDevices" | "requestDevice", error: unknown, elapsedMs?: number): Promise<void> {
  logInfo("error", `${step} failed${elapsedMs === undefined ? "" : ` (${after(elapsedMs)})`}: ${errorText(error)}`);
  // A permissions policy that `hidBlocker` could not see.
  if (isSecurityError(error)) return explainBlocker("blocked");
  answerAttempt(connectErrorNotice(step, uiMessage(error), await details));
}

/**
 * Opens Chrome's device picker, showing every supported device or only those that may be `model`: its USB
 * ids, and the devices it is identified among by product string.
 */
async function requestDevice(model?: ModelInfo): Promise<void> {
  const filters: HIDDeviceFilter[] = model
    ? [...model.hidIds.map(({ vendorId, productId }) => ({ vendorId, productId })), ...model.nameFilters]
    : hidFilters();
  logInfo("info", `requestDevice: picker with ${count(filters.length, "filter")}`);
  // Timed: an empty result sooner than a person could close the picker means it never opened.
  const called = performance.now();
  let devices: HIDDevice[];
  try {
    devices = await navigator.hid.requestDevice({ filters });
  } catch (error) {
    return stepFailed("requestDevice", error, performance.now() - called);
  }
  const elapsed = performance.now() - called;
  logInfo("info", chosenLine(devices, elapsed));
  if (devices.length === 0) {
    // A picker the user closed needs no answer; one that never opened is explained.
    const text = noDeviceNotice(elapsed, await details);
    if (text) answerAttempt(text);
    return;
  }
  const picked = pickDevice(devices);
  if (!picked) {
    logInfo("info", "requestDevice: not a supported model");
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
    answerAttempt(
      known
        ? t("notice.unsupported", { device: what, reason: unsupportedText(known.model).reason })
        : t("notice.unsupportedYet", { device: what }),
    );
    return;
  }
  await stop();
  await connectHid(picked.device, picked.modelId, true);
}

/**
 * A model's Connect, or a device picked in the sidebar: opens it if access was granted before, else asks
 * for it. The open device is closed only once another one is chosen. While simulating, switches to that
 * simulator. Without WebHID, says why it can't connect.
 */
async function openModel(model: ModelInfo): Promise<void> {
  const name = `${model.vendor} ${model.name}`;
  if (active?.modelId === model.id) return logAttempt(`connect ${name}: already open`);
  if (connecting) return logAttempt(`connect ${name}: another device is still opening`);
  const simulatorPage = simulatorHref(view, model.id);
  if (active && !active.hid && simulatorPage) {
    location.assign(simulatorPage);
    return;
  }
  if (blocker) {
    explainBlocker(blocker);
    return logAttempt(`connect ${name}: ${hidBlockerLog(blocker)}`);
  }
  await logAttempt(`connect ${name}`);
  let devices: HIDDevice[];
  try {
    devices = await navigator.hid.getDevices();
  } catch (error) {
    return stepFailed("getDevices", error);
  }
  logInfo("info", `getDevices: ${count(devices.length, "granted device")}`);
  const granted = pickDevice(devices, model.id);
  if (!granted) return requestDevice(model);
  await stop();
  await connectHid(granted.device, granted.modelId, true);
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
    attempt(() => openModel(model));
  },
  reportUrl: reportUrl(),
});
ui.deviceList.replaceChildren(deviceList.root);

/** Connect device: Chrome's picker for every supported device. Without WebHID, says why it can't connect. */
function connectDevice(): void {
  attempt(async () => {
    if (blocker) {
      explainBlocker(blocker);
      return logAttempt(`connect any supported device: ${hidBlockerLog(blocker)}`);
    }
    await logAttempt("connect any supported device");
    await requestDevice();
  });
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
    onConnect: (model) => (model ? attempt(() => openModel(model)) : connectDevice()),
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
    // The device that dropped off after a change is opened by its watch (`expectReconnect`).
    if (reconnecting?.connected(device)) return;
    const picked = active ? null : pickDevice([device]);
    if (picked) void connectHid(picked.device, picked.modelId);
  });
  navigator.hid.addEventListener("disconnect", ({ device }) => {
    // A drop expected after a change keeps the page and waits for the device to come back.
    if (reconnecting?.disconnected(device)) return;
    if (active?.hid === device) {
      void stop();
    }
  });
}

if (simulator) {
  void start(simulator.create(), simulator.modelId, null);
} else if (!blocker) {
  // Reconnect to a device the user already granted access to, logged once there is one. Nothing is said at
  // load: a failure (such as a SecurityError from a permissions policy that `hidBlocker` could not see) is
  // only logged, and explained when the user tries to connect.
  try {
    const devices = await navigator.hid.getDevices();
    if (devices.length > 0) {
      await logAttempt(`reconnect: ${count(devices.length, "granted device")}`);
      const picked = pickDevice(devices);
      if (picked) await connectHid(picked.device, picked.modelId);
      else logInfo("info", "reconnect: none of them is a supported model");
    }
  } catch (error) {
    await logEnvironment();
    logInfo("error", `reconnect: getDevices failed: ${errorText(error)}`);
  }
}
