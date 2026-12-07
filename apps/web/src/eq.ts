import {
  type Eq,
  type EqBand,
  type EqChannel,
  type EqEdit,
  type EqEditing,
  type EqSpec,
  eqResponse,
  type FilterType,
  type Limits,
  type LiveEq,
  type SettingSpec,
  type StereoEq,
} from "../wasm/dacctl_wasm.js";
import { choiceLabel, coreText, settingLabel } from "./core-text.ts";
import { type MessageKey, t } from "./i18n.ts";
import { exportPresets, loadPresets, mergePresets, readPresetFile, savePresets, type UserPreset } from "./presets.ts";
import type { Session } from "./session.ts";

/**
 * Parametric EQ editor. Band and Global Gain edits stay local until "Apply to device", because applying
 * writes the device's flash. Devices that keep their own presets (`spec.devicePresets`) get their EQ switch
 * (if the model has the `eq_enabled` setting) and preset choice in the panel, which change the device at
 * once (`setSetting`), and edit only their user presets. Without the setting the EQ counts as on unless the
 * driver reports `eq_enabled` 0.
 */
export interface EqPanel {
  readonly root: HTMLElement;
  /**
   * Shows the device's EQ. `undefined` means the driver has none to show: it is not known yet or, on
   * devices that keep their own presets, the EQ is off or the selected preset's values cannot be read.
   */
  show(eq: Eq | undefined): void;
  /** Shows an EQ setting the panel hosts (`eq_enabled`, `eq_preset`); others are ignored. */
  showSetting(key: string, value: number | undefined): void;
  /** Whether the panel holds edits not applied to the device ("Edited, not applied"), which a reload would lose. */
  hasUnappliedEdits(): boolean;
  // TOPPING PEQ
  /**
   * For EQs written as the user edits (`EqEditing.live`): sends what is still waiting and stores the preset, as the
   * official editor does when the user leaves it. Resolves at once for the others.
   */
  flush(): Promise<void>;
}

export interface EqActions {
  apply(eq: Eq): Promise<void>;
  /** Changes a setting the panel hosts. */
  setSetting?(key: string, value: number): Promise<void>;
  /** The name a device stores with one of its presets (`Driver.eqPresetName`), shown beside its number. */
  presetName?(preset: number): string | undefined;
  /** Renames a device preset, for devices that can (`Driver.eqPresetNameMax`, the longest name in bytes). */
  renamePreset?: { max: number; rename(preset: number, name: string): Promise<void> };
  /** Creates a device preset, for devices that can; `unavailable` says why not now. */
  createPreset?: { unavailable(): string | undefined; create(): Promise<void> };
  // TOPPING PEQ: devices whose official editor keeps the channels apart and writes as the user edits.
  /** How the device's editor works beyond the spec (`Driver.eqEditing`). Left out: one channel, "Apply". */
  editing?: EqEditing;
  /** Why the EQ cannot be written now (`Driver.eqUnavailable`, in English), or `undefined`. */
  unavailable?(): string | undefined;
  /** The selected preset with both channels and the band switches (`Driver.stereoEq`). */
  stereo?(): StereoEq | undefined;
  /** The writes of `editing.live`: the edits made (`Driver.liveEq`), the read after them, the save. */
  live?: {
    send(edits: EqEdit[]): Promise<void>;
    refresh(): Promise<void>;
    save(select: boolean): Promise<void>;
  };
  /** Stores a whole two-channel EQ into the selected preset (the official reset, `Driver.setStereoEq`). */
  setStereo?(eq: StereoEq): Promise<void>;
  /** Edits the selected preset's channels apart or as one (`Driver.setEqSeparate`). */
  setSeparate?(separate: boolean): Promise<void>;
  /** Deletes a device preset, for devices that can (`Driver.deletesEqPresets`); `unavailable` says why not now. */
  deletePreset?: { unavailable(preset: number): string | undefined; delete(preset: number): Promise<void> };
}

// TOPPING PEQ: the two-channel EQ as the panel edits it, mirroring the core's `StereoEq` (crates/dacctl-core/src/eq.rs).

/** The channel the panel shows for `view`: the left one for both. */
export function channelOf(eq: StereoEq, view: EqChannel): { eq: Eq; on: boolean[] } {
  return view === "right" ? { eq: eq.right, on: eq.rightOn } : { eq: eq.left, on: eq.leftOn };
}

/** The channel as it sounds: bands that are off are flat. */
export function audible(eq: Eq, on: readonly boolean[]): Eq {
  return { ...eq, bands: eq.bands.map((b, i) => (on[i] === false ? { ...b, gainDb: 0, filter: "peaking" } : { ...b })) };
}

/** Whether the channels differ in preamp or any band (the official editor asks before making them one). */
export function channelsDiffer(eq: StereoEq): boolean {
  const same = (a: EqBand, b: EqBand) => a.freqHz === b.freqHz && a.q === b.q && a.gainDb === b.gainDb && filterOf(a) === filterOf(b);
  return (
    eq.left.preampDb !== eq.right.preampDb ||
    eq.left.bands.some((b, i) => !same(b, eq.right.bands[i])) ||
    eq.leftOn.some((on, i) => on !== eq.rightOn[i])
  );
}

const changesValues = (e: Extract<EqEdit, { type: "band" }>) =>
  e.filter !== undefined || e.freqHz !== undefined || e.gainDb !== undefined || e.q !== undefined;

/**
 * An edit applied as the official editor applies one (core `StereoEq::apply`): a change of a band's values switches
 * it on unless the edit says otherwise; an edit of both channels leaves the right one a copy of the left.
 */
export function applyEdit(eq: StereoEq, edit: EqEdit): StereoEq {
  const next: StereoEq = {
    ...eq,
    left: { ...eq.left, bands: eq.left.bands.map((b) => ({ ...b })) },
    right: { ...eq.right, bands: eq.right.bands.map((b) => ({ ...b })) },
    leftOn: [...eq.leftOn],
    rightOn: [...eq.rightOn],
  };
  if (edit.type === "preamp") {
    if (edit.channel !== "right") next.left.preampDb = edit.db;
    if (edit.channel !== "left") next.right.preampDb = edit.db;
    return next;
  }
  const { eq: channel, on } = channelOf(next, edit.channel);
  const band = channel.bands[edit.band];
  if (!band) return next;
  if (edit.filter !== undefined) band.filter = edit.filter;
  if (edit.freqHz !== undefined) band.freqHz = edit.freqHz;
  if (edit.gainDb !== undefined) band.gainDb = edit.gainDb;
  if (edit.q !== undefined) band.q = edit.q;
  on[edit.band] = edit.on ?? (on[edit.band] || changesValues(edit));
  if (edit.channel === "both") {
    next.right = { ...next.left, preset: next.right.preset, bands: next.left.bands.map((b) => ({ ...b })) };
    next.rightOn = [...next.leftOn];
  }
  return next;
}

/**
 * The panel's actions for the shared PEQ features (TOPPING PEQ), from a session: how the driver's editor works, its
 * two-channel EQ, the writes as the user edits, the channel mode, the reset, and deleting a preset where the device
 * can. Every write goes through the session's queue (`Session.perform`).
 */
export function eqPanelActions(session: Session): Partial<EqActions> {
  const driver = session.driver;
  return {
    editing: driver.eqEditing(),
    unavailable: () => driver.eqUnavailable(),
    stereo: () => driver.stereoEq(),
    live: {
      send: (edits) => session.perform("live EQ", (d) => d.liveEq(edits)),
      refresh: () => session.perform("EQ state", (d) => d.liveEqRefresh()),
      save: (select) => session.perform(select ? "store EQ preset (selected first)" : "store EQ preset", (d) => d.saveEq(select)),
    },
    setStereo: (eq) => session.perform("reset EQ preset", (d) => d.setStereoEq(eq)),
    setSeparate: (separate) => session.perform(`EQ channels ${separate ? "L/R" : "L+R"}`, (d) => d.setEqSeparate(separate)),
    deletePreset: driver.deletesEqPresets()
      ? {
          unavailable: (preset) => driver.deleteEqPresetUnavailable(preset),
          delete: (preset) => session.perform(`delete EQ preset ${preset}`, (d) => d.deleteEqPreset(preset)),
        }
      : undefined,
  };
}

/**
 * Whether the response (preamp and bands) goes above 0 dB at any of `freqs`: the official PEQ editor's clipping warning
 * (`devicePeqClippingWarningMessage`, shown when its combined curve has a point above 1e-6 dB, `editor.js:6371`).
 */
export function clips(eq: Eq, sampleRateHz: number, freqs: Float64Array): boolean {
  return Array.from(eqResponse(eq, sampleRateHz, freqs)).some((db) => Number.isFinite(db) && db > 1e-6);
}

/** What a `LiveEqWriter` does with the device. */
export interface LiveEqIo {
  send(edits: EqEdit[]): Promise<void>;
  refresh(): Promise<void>;
  save(select: boolean): Promise<void>;
  /** A write failed. */
  failed(error: unknown): void;
  /** A save went out (the device's L/R mode may have changed with it). */
  saved(): void;
}

type Timer = ReturnType<typeof setTimeout>;

/**
 * Writes EQ edits as the official TOPPING PEQ editor does (`editor.js`, docs/protocols/topping/hid.md "PEQ 편집기"),
 * with its timing (`LiveEq`):
 *
 * - **Drag** (`oG`, `oO`): while a value is dragged, the latest value goes out, one flow at a time, the next no sooner
 *   than `dragMs` after the last one started. The driver ends each flow of band edits (`0x9E01` = 0).
 * - **Changes** (`o1` → `lW`, `oV`, `o$`): every change is also queued by channel and band, merged, with the band
 *   switched on when a value changed; `settleMs` after the last change (checked again while a drag or flow goes on)
 *   the queued changes go out together.
 * - **Preamp** (`cw`): sent at once; dacctl keeps one at a time and sends the latest when it is done.
 * - **Read** (`scheduleEqEnableStateRefresh`): `refreshMs` after the last value written.
 * - **Save** (`oX`): `saveMs` after the last change, the whole preset without selecting it; again after a save if a
 *   change came while it went out.
 * - **Leaving** (`oY`): `finish` sends what waits and stores the preset with it selected.
 */
export class LiveEqWriter {
  private readonly queued = new Map<string, Extract<EqEdit, { type: "band" }>>();
  private latest: EqEdit | null = null;
  private dragTimer: Timer | null = null;
  private sending = false;
  private lastStart = 0;
  private dragging = false;
  private settleTimer: Timer | null = null;
  private saveTimer: Timer | null = null;
  private saving: Promise<void> | null = null;
  private saveWanted = false;
  private refreshTimer: Timer | null = null;
  private preampLatest: EqEdit | null = null;
  private preampSending = false;

  constructor(
    private readonly timing: LiveEq,
    private readonly io: LiveEqIo,
  ) {}

  /** A change the user made; `drag` while a value is being dragged (a slider moving). */
  change(edit: EqEdit, drag = false): void {
    if (edit.type === "preamp") {
      void this.sendPreamp(edit);
      this.scheduleSave();
      return;
    }
    const queued = edit.on === undefined && changesValues(edit) ? { ...edit, on: true } : edit;
    const key = `${edit.channel}:${edit.band}`;
    const before = this.queued.get(key);
    const defined = Object.fromEntries(Object.entries(queued).filter(([, v]) => v !== undefined));
    this.queued.set(key, before ? { ...before, ...defined } : queued);
    if (drag) {
      this.dragging = true;
      this.preview(edit);
    }
    this.scheduleSettle();
    this.scheduleSave();
  }

  /** The drag ended (the official `oQ(null)`): its latest value is dropped; the queued changes carry it. */
  endDrag(): void {
    this.dragging = false;
    this.latest = null;
    this.clear("dragTimer");
  }

  /** Whether nothing waits to be written or stored. */
  idle(): boolean {
    return (
      this.queued.size === 0 &&
      this.latest === null &&
      this.preampLatest === null &&
      !this.sending &&
      !this.preampSending &&
      this.saving === null &&
      this.dragTimer === null &&
      this.settleTimer === null &&
      this.saveTimer === null
    );
  }

  /** Sends what waits and stores the preset, selected first (the official `oY`, when the user leaves it). */
  async finish(): Promise<void> {
    this.clear("saveTimer");
    this.saveWanted = false;
    if (this.saving) await this.saving;
    await this.sendNow();
    await this.runSave(true);
  }

  /** Sends the changes that wait now, without storing them (before the channel mode changes). */
  async sendNow(): Promise<void> {
    this.endDrag();
    this.clear("settleTimer");
    for (let i = 0; i < 20 && (this.sending || this.preampSending); i++) await new Promise((r) => setTimeout(r, 10));
    await this.flush();
  }

  /** Drops everything waiting (another preset is shown, the device went away). */
  cancel(): void {
    this.endDrag();
    this.queued.clear();
    this.preampLatest = null;
    this.saveWanted = false;
    for (const timer of ["settleTimer", "saveTimer", "refreshTimer"] as const) this.clear(timer);
  }

  private clear(timer: "dragTimer" | "settleTimer" | "saveTimer" | "refreshTimer"): void {
    const id = this[timer];
    if (id !== null) clearTimeout(id);
    this[timer] = null;
  }

  private preview(edit: EqEdit): void {
    this.latest = edit;
    if (this.sending || this.dragTimer !== null) return;
    const wait = Math.max(0, this.timing.dragMs - (Date.now() - this.lastStart));
    if (wait <= 0) void this.runPreview();
    else this.dragTimer = setTimeout(() => ((this.dragTimer = null), void this.runPreview()), wait);
  }

  private async runPreview(): Promise<void> {
    if (this.saving || this.sending) return;
    const edit = this.latest;
    this.latest = null;
    if (!edit) return;
    this.sending = true;
    this.lastStart = Date.now();
    try {
      await this.io.send([edit]);
      this.scheduleRefresh();
    } catch (error) {
      this.io.failed(error);
    } finally {
      this.sending = false;
      if (this.latest && this.dragTimer === null) {
        const wait = Math.max(0, this.timing.dragMs - (Date.now() - this.lastStart));
        this.dragTimer = setTimeout(() => ((this.dragTimer = null), void this.runPreview()), wait);
      }
    }
  }

  private scheduleSettle(): void {
    this.clear("settleTimer");
    const check = () => {
      this.settleTimer = null;
      if (this.dragging || this.sending || this.dragTimer !== null || this.latest !== null || this.saving) {
        this.settleTimer = setTimeout(check, this.timing.settleMs);
        return;
      }
      void this.flush();
    };
    this.settleTimer = setTimeout(check, this.timing.settleMs);
  }

  private async flush(): Promise<void> {
    if (this.queued.size === 0) return;
    const edits = [...this.queued.values()];
    this.queued.clear();
    try {
      await this.io.send(edits);
      this.scheduleRefresh();
    } catch (error) {
      this.io.failed(error);
    }
  }

  private async sendPreamp(edit: EqEdit): Promise<void> {
    this.preampLatest = edit;
    if (this.preampSending) return;
    this.preampSending = true;
    try {
      for (let next: EqEdit | null = this.preampLatest; next; next = this.preampLatest) {
        this.preampLatest = null;
        await this.io.send([next]);
        this.scheduleRefresh();
      }
    } catch (error) {
      this.preampLatest = null;
      this.io.failed(error);
    } finally {
      this.preampSending = false;
    }
  }

  private scheduleRefresh(): void {
    this.clear("refreshTimer");
    this.refreshTimer = setTimeout(() => {
      this.refreshTimer = null;
      this.io.refresh().catch((error: unknown) => this.io.failed(error));
    }, this.timing.refreshMs);
  }

  private scheduleSave(): void {
    this.saveWanted = true;
    this.clear("saveTimer");
    this.saveTimer = setTimeout(() => {
      this.saveTimer = null;
      if (this.saving) return this.scheduleSave();
      this.saveWanted = false;
      void this.runSave(false);
    }, this.timing.saveMs);
  }

  private runSave(select: boolean): Promise<void> {
    const run = (async () => {
      let done = false;
      try {
        await this.io.save(select);
        done = true;
      } catch (error) {
        this.io.failed(error);
      } finally {
        this.saving = null;
        if (this.saveWanted && this.saveTimer === null) this.scheduleSave();
      }
      if (done) this.io.saved();
    })();
    this.saving = run;
    return run;
  }
}

/** The EQ settings a panel hosts for devices that keep their own presets. */
export interface EqDeviceSettings {
  enabled?: SettingSpec;
  preset?: SettingSpec;
}

/** Keys of the settings an EQ panel hosts instead of the settings list. */
export const EQ_PANEL_SETTINGS = ["eq_enabled", "eq_preset"];

/** Filter shapes with the short name of the sliders' menus (the same in every language) and the long name's key. */
const FILTERS: [FilterType, string, MessageKey][] = [
  ["peaking", "PK", "eq.filterPeaking"],
  ["low_shelf", "LS", "eq.filterLowShelf"],
  ["high_shelf", "HS", "eq.filterHighShelf"],
  ["band_pass", "BP", "eq.filterBandPass"],
  ["low_pass", "LP", "eq.filterLowPass"],
  ["high_pass", "HP", "eq.filterHighPass"],
  ["all_pass", "AP", "eq.filterAllPass"],
];

type View = "sliders" | "table";
type SliderMode = "gain" | "q";

const SVG_NS = "http://www.w3.org/2000/svg";
/** Chart coordinates: the height is fixed, the width follows the element so the chart never stretches. */
const WIDTH = 600;
const HEIGHT = 200;
const DB_RANGE = 18;
const CURVE_POINTS = 160;
/** Q sliders move on a log scale over this many steps. */
const Q_STEPS = 1000;
const VIEW_KEY = "dacctl.eqView";

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  props: Partial<HTMLElementTagNameMap[K]> = {},
  ...children: (Node | string)[]
): HTMLElementTagNameMap[K] {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children);
  return node;
}

function svg<K extends keyof SVGElementTagNameMap>(tag: K, attrs: Record<string, string | number>): SVGElementTagNameMap[K] {
  const node = document.createElementNS(SVG_NS, tag);
  for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, String(v));
  return node;
}

/**
 * Whether the EQ has a global gain to set. A spec whose global gain range is a single value has none (TANCHJIM's
 * KT Micro earphones keep it at 0 dB): the panel hides its row and the start page leaves it out of the summary.
 */
export function hasGlobalGain(spec: Pick<EqSpec, "preampDb">): boolean {
  return spec.preampDb.min !== spec.preampDb.max;
}

function clone(eq: Eq): Eq {
  return { preampDb: eq.preampDb, bands: eq.bands.map((b) => ({ ...b })), preset: eq.preset };
}

const filterOf = (b: EqBand): FilterType => b.filter ?? "peaking";

/**
 * Same values at the device's resolution (half a step of 1/256 for Q and gain, a twentieth of a dB for
 * the global gain), ignoring the preset number.
 */
function sameEq(a: Eq, b: Eq): boolean {
  const near = (x: number, y: number, tolerance: number) => Math.abs(x - y) <= tolerance;
  return (
    near(a.preampDb, b.preampDb, 0.05) &&
    a.bands.length === b.bands.length &&
    a.bands.every(
      (x, i) =>
        near(x.freqHz, b.bands[i].freqHz, 0.5) &&
        near(x.q, b.bands[i].q, 0.5 / 256) &&
        near(x.gainDb, b.bands[i].gainDb, 0.5 / 256) &&
        filterOf(x) === filterOf(b.bands[i]),
    )
  );
}

/** The EQ at the device's resolution, as it would read back. */
function quantize(eq: Eq, spec: EqSpec): Eq {
  const snap = (v: number, l: Limits) => (l.step > 0 ? Math.round(v / l.step) * l.step : v);
  return {
    ...eq,
    preampDb: snap(eq.preampDb, spec.preampDb),
    bands: eq.bands.map((b) => ({ ...b, freqHz: snap(b.freqHz, spec.freqHz), q: snap(b.q, spec.q), gainDb: snap(b.gainDb, spec.gainDb) })),
  };
}

function inLimits(value: number, l: Limits): boolean {
  return Number.isFinite(value) && value >= l.min && value <= l.max;
}

function round(value: number, digits: number): number {
  const f = 10 ** digits;
  return Math.round(value * f) / f;
}

function formatFreq(hz: number): string {
  return hz >= 1000 ? `${round(hz / 1000, 2)}k` : String(Math.round(hz));
}

/** Tells a styled vertical slider how far to colour its track (see `input.vertical` in style.css). */
function showFill(slider: HTMLInputElement): void {
  const min = Number(slider.min);
  const span = Number(slider.max) - min;
  const fraction = span > 0 ? (Number(slider.value) - min) / span : 0;
  slider.style.setProperty("--fill", String(Math.min(1, Math.max(0, fraction))));
}

function segmented<T extends string>(options: [T, string][], onChange: (value: T) => void) {
  const buttons = options.map(([value, label]) => {
    const b = el("button", { type: "button", textContent: label });
    b.addEventListener("click", () => onChange(value));
    return [value, b] as const;
  });
  return {
    root: el("div", { className: "toggle" }, ...buttons.map(([, b]) => b)),
    select(value: T) {
      for (const [v, b] of buttons) b.classList.toggle("on", v === value);
    },
  };
}

export function createEqPanel(
  spec: EqSpec,
  modelId: string,
  actions: EqActions,
  deviceSettings: EqDeviceSettings = {},
): EqPanel {
  const devicePresets = spec.devicePresets;
  const hasFilters = spec.filterTypes.length > 1;
  const filterOptions = (short: boolean) =>
    FILTERS.filter(([type]) => spec.filterTypes.includes(type)).map(([type, abbreviation, name]) =>
      el("option", { value: type, textContent: short ? abbreviation : t(name) }),
    );
  const fMin = spec.freqHz.min;
  const fMax = spec.freqHz.max;
  let width = WIDTH;
  const x = (f: number) => (Math.log10(f / fMin) / Math.log10(fMax / fMin)) * width;
  const y = (db: number) => HEIGHT / 2 - (db / DB_RANGE) * (HEIGHT / 2);
  const freqs = Float64Array.from({ length: CURVE_POINTS }, (_, i) => fMin * (fMax / fMin) ** (i / (CURVE_POINTS - 1)));
  const qToSlider = (q: number) => (Math.log(q / spec.q.min) / Math.log(spec.q.max / spec.q.min)) * Q_STEPS;
  const sliderToQ = (v: number) => round(spec.q.min * (spec.q.max / spec.q.min) ** (v / Q_STEPS), 2);
  /** The flat setting, numbered as the official preset with the same values (NiceHCK "Balanced"). */
  const flat = (): Eq => {
    const eq: Eq = { preampDb: 0, bands: spec.defaultBands.map((b) => ({ ...b })) };
    return { ...eq, preset: spec.presets.find((p) => sameEq(p.eq, eq))?.eq.preset };
  };

  let device: Eq | undefined;
  /** Set when the driver last reported that it has no EQ to show (`show(undefined)`). */
  let noEq = false;
  let draft = flat();
  let busy = false;
  /** Set when the device reported its EQ while an apply was under way (drivers that read back). */
  let readBack = false;
  /** Device EQ switch and selected preset, for devices that keep their own presets. */
  let eqOn: number | undefined;
  let devicePreset: number | undefined;
  let userPresets = loadPresets(modelId, spec.bands);
  let view: View = localStorage.getItem(VIEW_KEY) === "table" ? "table" : "sliders";
  let mode: SliderMode = "gain";
  /** The validation problem the message shows, if any: cleared once the edit is valid again. */
  let problemShown: string | null = null;

  // TOPPING PEQ: an EQ written as the user edits, with its channels apart (`actions.editing`). The panel edits a local
  // copy of the device's two-channel EQ (`stereo`) and hands each change to the writer, which sends it with the
  // official editor's timing; `draft` and `device` are then the channel shown.
  const editing = actions.editing;
  const liveIo = actions.live;
  const live = editing?.live && liveIo && actions.stereo ? editing.live : null;
  let stereo: StereoEq | undefined;
  /** The channel shown and edited: both (L+R), or one of them (L/R). */
  let channel: EqChannel = "both";
  /** The side the panel showed last in L/R, which it goes back to (the official editor's `le`). */
  let side: "left" | "right" = "left";
  /** Why the EQ cannot be written now (`actions.unavailable`), as last shown. */
  let locked: string | undefined;
  const writer = live
    ? new LiveEqWriter(live, {
        send: (edits) => liveIo!.send(edits),
        refresh: () => liveIo!.refresh(),
        save: (select) => liveIo!.save(select),
        failed: (error) => {
          message.textContent = error instanceof Error ? error.message : String(error);
        },
        saved: () => {
          // The save may have changed the device's L/R mode (the official save's mask): show it once nothing waits.
          if (writer?.idle()) pullStereo(false);
          render(false);
        },
      })
    : null;
  /** The shown channel of `stereo` as `draft` and `device`. */
  const showChannel = () => {
    if (!stereo) return;
    const shown = channelOf(stereo, channel).eq;
    draft = clone(shown);
    device = clone(shown);
  };
  /** Takes the driver's two-channel EQ; `reset` when another preset is shown (its mode decides the channel). */
  function pullStereo(reset: boolean): void {
    const next = actions.stereo?.();
    const modeChanged = next !== undefined && (stereo === undefined || next.separate !== stereo.separate);
    stereo = next;
    if (next && (reset || modeChanged)) channel = next.separate ? side : "both";
    if (next) showChannel();
    else device = undefined;
  }

  // Curve
  const chart = svg("svg", { viewBox: `0 0 ${WIDTH} ${HEIGHT}`, class: "eq-curve", role: "img" });
  chart.setAttribute("aria-label", t("eq.response"));
  const grid = svg("g", {});
  const drawGrid = () => {
    grid.replaceChildren();
    for (const db of [-12, -6, 0, 6, 12]) {
      grid.append(svg("line", { x1: 0, x2: width, y1: y(db), y2: y(db), class: db === 0 ? "grid zero" : "grid" }));
      grid.append(Object.assign(svg("text", { x: 4, y: y(db) - 3, class: "axis" }), { textContent: `${db > 0 ? "+" : ""}${db}` }));
    }
    for (const f of [100, 1000, 10000]) {
      grid.append(svg("line", { x1: x(f), x2: x(f), y1: 0, y2: HEIGHT, class: "grid" }));
      grid.append(Object.assign(svg("text", { x: x(f) + 3, y: HEIGHT - 4, class: "axis" }), { textContent: formatFreq(f) }));
    }
  };
  drawGrid();
  const devicePath = svg("path", { class: "curve device" });
  const draftPath = svg("path", { class: "curve draft" });
  chart.append(grid, devicePath, draftPath);
  // Widen the coordinate space with the element, so a wide window gets a wide chart, not a tall one.
  new ResizeObserver(() => {
    const { width: w, height: h } = chart.getBoundingClientRect();
    const next = h > 0 ? Math.round((w / h) * HEIGHT) : 0;
    if (next <= 0 || next === width) return;
    width = next;
    chart.setAttribute("viewBox", `0 0 ${width} ${HEIGHT}`);
    drawGrid();
    render(false);
  }).observe(chart);
  const pathFor = (eq: Eq) => {
    const db = eqResponse(eq, spec.sampleRateHz, freqs);
    return Array.from(db, (v, i) => `${i === 0 ? "M" : "L"}${x(freqs[i]).toFixed(1)},${y(Math.max(-DB_RANGE, Math.min(DB_RANGE, v))).toFixed(1)}`).join("");
  };

  // Preset bar
  const presetSelect = el("select", { className: "eq-preset" });
  presetSelect.addEventListener("change", () => {
    const preset = presetByNumber(Number(presetSelect.value));
    if (preset) draft = { ...clone(preset.eq), preset: preset.number };
    message.textContent = "";
    render(true);
  });
  const saveButton = el("button", { type: "button", textContent: t("eq.save") });
  const saveAsButton = el("button", { type: "button", textContent: t("eq.saveAs") });
  const deleteButton = el("button", { type: "button", textContent: t("eq.delete") });
  const exportButton = el("button", { type: "button", textContent: t("eq.export") });
  const importButton = el("button", { type: "button", textContent: t("eq.import") });
  const importInput = el("input", { type: "file", accept: "application/json,.json", hidden: true });

  const storeUser = (presets: UserPreset[]) => {
    userPresets = presets;
    savePresets(modelId, presets);
  };
  const values = (eq: Eq): Eq => ({ preampDb: eq.preampDb, bands: eq.bands.map((b) => ({ ...b })) });
  const currentUser = () => userPresets.find((p) => p.index === draft.preset);
  saveButton.addEventListener("click", () => {
    const preset = currentUser();
    if (!preset) return;
    storeUser(userPresets.map((p) => (p === preset ? { ...p, eq: values(draft) } : p)));
    message.textContent = t("eq.saved", { name: preset.name });
    render(false);
  });
  saveAsButton.addEventListener("click", () => {
    const name = prompt(t("eq.presetName"), currentUser()?.name ?? t("eq.defaultName"))?.trim();
    if (!name) return;
    if (userPresets.some((p) => p.name === name) && !confirm(t("eq.confirmReplace", { name }))) return;
    try {
      storeUser(mergePresets(userPresets, [{ name, eq: values(draft) }]));
    } catch (error) {
      message.textContent = error instanceof Error ? error.message : String(error);
      return;
    }
    // The device learns the new number when this EQ is applied.
    draft.preset = userPresets.find((p) => p.name === name)?.index;
    message.textContent = t("eq.savedAs", { name, index: String(draft.preset) });
    render(false);
  });
  deleteButton.addEventListener("click", () => {
    const preset = currentUser();
    if (!preset || !confirm(t("eq.confirmDelete", { name: preset.name }))) return;
    storeUser(userPresets.filter((p) => p !== preset));
    message.textContent = t("eq.deleted", { name: preset.name });
    render(false);
  });
  exportButton.addEventListener("click", () => exportPresets(modelId, userPresets));
  importButton.addEventListener("click", () => importInput.click());
  importInput.addEventListener("change", async () => {
    const file = importInput.files?.[0];
    importInput.value = "";
    if (!file) return;
    try {
      const incoming = await readPresetFile(file, modelId, spec.bands);
      storeUser(mergePresets(userPresets, incoming));
      message.textContent = t("eq.imported", { count: incoming.length });
    } catch (error) {
      message.textContent = error instanceof Error ? error.message : String(error);
    }
    render(false);
  });

  // Device presets: EQ switch, preset choice and saving, in place of the preset library.
  const eqSwitch = el("input", { type: "checkbox", className: "switch" });
  eqSwitch.setAttribute("role", "switch");
  const switchLabel = deviceSettings.enabled ? settingLabel(deviceSettings.enabled) : t("eq.switch");
  eqSwitch.setAttribute("aria-label", switchLabel);
  const deviceSelect = el("select", { className: "eq-preset" });
  deviceSelect.setAttribute("aria-label", deviceSettings.preset ? settingLabel(deviceSettings.preset) : t("eq.preset"));
  const presetChoices = (deviceSettings.preset?.kind.type === "choice" ? deviceSettings.preset.kind.choices : []).map((c) => ({
    ...c,
    label: choiceLabel("eq_preset", c),
  }));
  const editable = (n: number | undefined) => n !== undefined && (devicePresets?.editable.includes(n) ?? false);
  const unknownPreset = el("option", { value: "", textContent: "—", hidden: true });
  deviceSelect.append(
    unknownPreset,
    el("optgroup", { label: t("eq.builtIn") }, ...presetChoices.filter((c) => !editable(c.value)).map((c) => el("option", { value: String(c.value), textContent: c.label }))),
    el("optgroup", { label: t("eq.user") }, ...presetChoices.filter((c) => editable(c.value)).map((c) => el("option", { value: String(c.value), textContent: c.label }))),
  );
  // Device presets with stored names show them: "EQ1: Bass 1" (as the official app's selector).
  const renameButton = el("button", { type: "button", textContent: t("eq.rename") });
  const createButton = el("button", { type: "button", textContent: t("eq.newPreset") });
  const nameOptions = () => {
    for (const option of deviceSelect.querySelectorAll("option")) {
      const choice = presetChoices.find((c) => String(c.value) === option.value);
      const name = choice && actions.presetName?.(choice.value);
      if (choice) option.textContent = name ? `${choice.label}: ${name}` : choice.label;
    }
  };
  renameButton.addEventListener("click", () => {
    const rename = actions.renamePreset;
    if (!rename || devicePreset === undefined) return;
    const name = prompt(t("eq.renamePrompt", { max: rename.max }), actions.presetName?.(devicePreset) ?? "");
    if (name === null) return;
    busy = true;
    render(true);
    void rename
      .rename(devicePreset, name)
      .catch((error: unknown) => (message.textContent = error instanceof Error ? error.message : String(error)))
      .finally(() => {
        busy = false;
        render(true);
      });
  });
  createButton.addEventListener("click", () => {
    const create = actions.createPreset;
    if (!create || create.unavailable() !== undefined || !confirm(t("eq.newPresetConfirm"))) return;
    busy = true;
    render(true);
    void create
      .create()
      .catch((error: unknown) => (message.textContent = error instanceof Error ? error.message : String(error)))
      .finally(() => {
        busy = false;
        render(true);
      });
  });
  const userLabels = presetChoices.filter((c) => editable(c.value)).map((c) => c.label);
  /** The presets that can be edited, for the hint: "USER1–USER10". */
  const userPresetNames = userLabels.length > 1 ? `${userLabels[0]}–${userLabels.at(-1)}` : (userLabels[0] ?? t("eq.aUserPreset"));
  const hint = el("p", { className: "eq-hint muted" });
  const setSetting = async (key: string, value: number) => {
    busy = true;
    render(true);
    try {
      await actions.setSetting?.(key, value);
    } finally {
      busy = false;
      render(true);
    }
  };
  eqSwitch.addEventListener("change", () => void setSetting("eq_enabled", eqSwitch.checked ? 1 : 0));
  deviceSelect.addEventListener("change", () => {
    const chosen = Number(deviceSelect.value);
    // TOPPING PEQ: the official editor stores the preset it leaves before it selects another (`oS`, `oY`).
    void (writer ? writer.finish() : Promise.resolve()).then(() => setSetting("eq_preset", chosen));
  });
  const presetLabel = (n: number | undefined) => presetChoices.find((c) => c.value === n)?.label ?? (n === undefined ? "—" : `#${n}`);
  // Without an EQ switch here, the EQ counts as on unless the driver reported it off on the device.
  const hasSwitch = deviceSettings.enabled !== undefined;
  const isOn = () => (hasSwitch ? eqOn === 1 : eqOn !== 0);
  // TOPPING PEQ: where choosing a preset turns the EQ on (the official selector), the hint says so.
  const pickTurnsOn = editing?.presetTurnsOn === true;
  const offHint = t(pickTurnsOn ? "eq.hintOffPick" : hasSwitch ? "eq.hintOffSwitch" : "eq.hintOffDevice");

  // Sliders view
  const viewToggle = segmented<View>(
    [
      ["sliders", t("eq.sliders")],
      ["table", t("eq.table")],
    ],
    (v) => {
      view = v;
      localStorage.setItem(VIEW_KEY, v);
      render(true);
    },
  );
  const modeToggle = segmented<SliderMode>(
    [
      ["gain", t("eq.gain")],
      ["q", t("eq.q")],
    ],
    (m) => {
      mode = m;
      render(true);
    },
  );
  modeToggle.root.classList.add("mode");
  // TOPPING PEQ: a band's on/off switch, for devices that have one (`editing.bandSwitches`).
  const bandSwitch = (i: number) => {
    const box = el("input", { type: "checkbox", className: "band-on" });
    box.setAttribute("aria-label", t("eq.bandOn", { band: i + 1 }));
    box.addEventListener("change", () => toggleBand(i, box.checked));
    return box;
  };
  const switches = editing?.bandSwitches === true && live !== null;
  const columns = spec.defaultBands.map((_, i) => {
    const freq = el("input", { type: "number", className: "freq", min: String(fMin), max: String(fMax), step: "1" });
    const slider = el("input", { type: "range", className: "vertical" });
    const value = el("input", { type: "number", className: "value" });
    freq.addEventListener("input", () => edit(i, { freqHz: Number(freq.value) }));
    // A slider moves as a drag (written while it moves, TOPPING PEQ); its `change` ends the drag.
    slider.addEventListener("input", () =>
      edit(i, mode === "gain" ? { gainDb: Number(slider.value) } : { q: sliderToQ(Number(slider.value)) }, true),
    );
    slider.addEventListener("change", () => writer?.endDrag());
    value.addEventListener("input", () => edit(i, mode === "gain" ? { gainDb: Number(value.value) } : { q: Number(value.value) }));
    const unit = el("span", { className: "unit" });
    const filter = el("select", { className: "filter" }, ...filterOptions(true));
    filter.setAttribute("aria-label", t("eq.bandFilter", { band: i + 1 }));
    filter.addEventListener("change", () => edit(i, { filter: filter.value as FilterType }));
    const on = bandSwitch(i);
    const head = el("span", { className: "muted" }, String(i + 1));
    const root = el("div", { className: "eq-column" }, head, ...(switches ? [on] : []), freq, ...(hasFilters ? [filter] : []), unit, slider, value);
    return { root, freq, slider, value, unit, filter, on };
  });
  const slidersView = el("div", { className: "eq-sliders" }, ...columns.map((c) => c.root));

  // Table view
  const numberInput = (l: Limits, step: number) =>
    el("input", { type: "number", min: String(l.min), max: String(l.max), step: String(step) });
  const rows = spec.defaultBands.map((_, i) => {
    const freq = numberInput(spec.freqHz, 1);
    const gain = numberInput(spec.gainDb, 0.1);
    const gainSlider = el("input", { type: "range", min: String(spec.gainDb.min), max: String(spec.gainDb.max), step: "0.1" });
    const q = numberInput(spec.q, 0.01);
    freq.addEventListener("input", () => edit(i, { freqHz: Number(freq.value) }));
    q.addEventListener("input", () => edit(i, { q: Number(q.value) }));
    gain.addEventListener("input", () => edit(i, { gainDb: Number(gain.value) }));
    gainSlider.addEventListener("input", () => edit(i, { gainDb: Number(gainSlider.value) }, true));
    gainSlider.addEventListener("change", () => writer?.endDrag());
    const filter = el("select", {}, ...filterOptions(false));
    filter.setAttribute("aria-label", t("eq.bandFilter", { band: i + 1 }));
    filter.addEventListener("change", () => edit(i, { filter: filter.value as FilterType }));
    const on = bandSwitch(i);
    const tr = el(
      "tr",
      {},
      el("td", { className: "muted" }, String(i + 1)),
      ...(switches ? [el("td", {}, on)] : []),
      ...(hasFilters ? [el("td", {}, filter)] : []),
      el("td", {}, freq),
      el("td", { className: "gain" }, gainSlider, gain),
      el("td", {}, q),
    );
    return { tr, freq, gain, gainSlider, q, filter, on };
  });
  const table = el(
    "table",
    { className: "eq-bands" },
    el(
      "thead",
      {},
      el(
        "tr",
        {},
        el("th", {}, "#"),
        ...(switches ? [el("th", {}, t("eq.columnOn"))] : []),
        ...(hasFilters ? [el("th", {}, t("eq.columnType"))] : []),
        el("th", {}, t("eq.columnFreq")),
        el("th", {}, t("eq.columnGain")),
        el("th", {}, t("eq.q")),
      ),
    ),
    el("tbody", {}, ...rows.map((r) => r.tr)),
  );

  const preampSlider = el("input", {
    type: "range",
    min: String(spec.preampDb.min),
    max: String(spec.preampDb.max),
    step: String(spec.preampDb.step || 1),
  });
  const preampValue = el("output", { className: "range-value" });
  preampSlider.addEventListener("input", () => {
    draft.preampDb = Number(preampSlider.value);
    // TOPPING PEQ: written at once, as the official editor's preamp control (`cw`).
    if (writer && stereo && inLimits(draft.preampDb, spec.preampDb)) {
      const change: EqEdit = { type: "preamp", channel, db: draft.preampDb };
      stereo = applyEdit(stereo, change);
      showChannel();
      writer.change(change);
    }
    render(false);
  });
  const preamp = el("div", { className: "eq-preamp" }, el("span", { className: "setting-label" }, t("eq.globalGain")), preampSlider, preampValue);
  preamp.hidden = !hasGlobalGain(spec);

  // TOPPING PEQ: the channel switch (the official editor's L+R / L/R, with L and R the sides it shows), the clipping
  // warning, and deleting a preset.
  const channelToggle = segmented<EqChannel>(
    [
      ["both", t("eq.channelBoth")],
      ["left", t("eq.channelLeft")],
      ["right", t("eq.channelRight")],
    ],
    (c) => void switchChannel(c),
  );
  channelToggle.root.classList.add("eq-channels");
  channelToggle.root.setAttribute("aria-label", t("eq.channels"));
  channelToggle.root.hidden = !(editing?.channels && live);
  const clipping = el("p", { className: "eq-clipping", textContent: t("eq.clipping"), hidden: true });
  clipping.setAttribute("role", "status");
  const deleteDeviceButton = el("button", { type: "button", textContent: t("eq.deletePreset") });
  deleteDeviceButton.addEventListener("click", () => {
    const remove = actions.deletePreset;
    if (!remove || devicePreset === undefined || remove.unavailable(devicePreset) !== undefined) return;
    const name = actions.presetName?.(devicePreset) ?? presetLabel(devicePreset);
    if (!confirm(t("eq.deletePresetConfirm", { name }))) return;
    busy = true;
    render(true);
    void remove
      .delete(devicePreset)
      .catch((error: unknown) => (message.textContent = error instanceof Error ? error.message : String(error)))
      .finally(() => {
        busy = false;
        render(true);
      });
  });

  // Actions
  const applyButton = el("button", { type: "button", className: "primary", textContent: t("eq.apply") });
  const revertButton = el("button", { type: "button", textContent: t("eq.revert") });
  const flatButton = el("button", { type: "button", textContent: t("eq.flat") });
  const message = el("span", { className: "eq-message muted" });
  const status = el("span", { className: "muted" });

  applyButton.addEventListener("click", async () => {
    busy = true;
    render(true);
    message.textContent = t("eq.applying");
    readBack = false;
    try {
      const applied = clone(draft);
      await actions.apply(applied);
      if (!readBack) {
        device = applied;
      } else if (!sameEq(device!, quantize(applied, spec))) {
        // The device's own values are shown; the edits stay so they can be applied again.
        message.textContent = t("eq.notTaken");
        return;
      } else {
        draft = clone(device!);
      }
      message.textContent = devicePresets ? t("eq.appliedTo", { preset: presetLabel(devicePreset) }) : t("eq.applied");
    } catch (error) {
      message.textContent = error instanceof Error ? error.message : String(error);
    } finally {
      busy = false;
      render(true);
    }
  });
  revertButton.addEventListener("click", () => {
    if (device) draft = clone(device);
    message.textContent = "";
    render(true);
  });
  flatButton.addEventListener("click", () => {
    // TOPPING PEQ: the official reset (`o_`): asked first, then every band on, peaking, 0 dB, 632 Hz, Q 0.707 and
    // the preamps 0 dB, stored at once.
    if (writer && stereo && actions.setStereo) {
      if (!confirm(t("eq.resetConfirm"))) return;
      const bands = () => stereo!.left.bands.map((): EqBand => ({ freqHz: 632, q: 0.707, gainDb: 0, filter: "peaking" }));
      const reset: StereoEq = {
        left: { ...stereo.left, preampDb: 0, bands: bands() },
        right: { ...stereo.right, preampDb: 0, bands: bands() },
        leftOn: stereo.leftOn.map(() => true),
        rightOn: stereo.rightOn.map(() => true),
        separate: stereo.separate,
      };
      writer.cancel();
      void runDevice(() => actions.setStereo!(reset));
      return;
    }
    draft = devicePresets ? { ...flat(), preset: devicePreset } : flat();
    message.textContent = "";
    render(true);
  });

  const root = el(
    "section",
    { className: "card eq" },
    el("div", { className: "device-head" }, el("h2", {}, t("eq.title")), status),
    devicePresets
      ? el(
          "div",
          { className: "eq-toolbar" },
          ...(hasSwitch ? [el("label", { className: "eq-switch" }, eqSwitch, switchLabel)] : []),
          deviceSelect,
          ...(actions.renamePreset ? [renameButton] : []),
          ...(actions.createPreset ? [createButton] : []),
          ...(actions.deletePreset ? [deleteDeviceButton] : []),
          channelToggle.root,
        )
      : el(
          "div",
          { className: "eq-toolbar" },
          presetSelect,
          saveButton,
          saveAsButton,
          deleteButton,
          el("span", { className: "spacer" }),
          exportButton,
          importButton,
          importInput,
        ),
    hint,
    chart,
    el("div", { className: "eq-toolbar" }, viewToggle.root, modeToggle.root),
    slidersView,
    table,
    preamp,
    clipping,
    el("div", { className: "eq-actions" }, applyButton, revertButton, flatButton, message),
  );

  /** Changes band `i` of the channel shown; `drag` while a slider moves. Written at once when live (TOPPING PEQ). */
  function edit(i: number, change: Partial<EqBand>, drag = false): void {
    Object.assign(draft.bands[i], change);
    if (writer && stereo && problem() === null) {
      const { filter, freqHz, gainDb, q } = change;
      const bandEdit: EqEdit = { type: "band", channel, band: i, filter, freqHz, gainDb, q };
      stereo = applyEdit(stereo, bandEdit);
      showChannel();
      writer.change(bandEdit, drag);
    }
    render(false);
  }

  // TOPPING PEQ

  /** Switches band `i` of the channel shown on or off (the official band card's switch). */
  function toggleBand(i: number, on: boolean): void {
    if (!writer || !stereo) return;
    const change: EqEdit = { type: "band", channel, band: i, on };
    stereo = applyEdit(stereo, change);
    showChannel();
    writer.change(change);
    render(true);
  }

  /** Runs a device change that replaces the EQ (reset, L+R / L/R), then shows what the driver keeps. */
  async function runDevice(work: () => Promise<void>): Promise<void> {
    busy = true;
    render(true);
    try {
      await work();
    } catch (error) {
      message.textContent = error instanceof Error ? error.message : String(error);
    } finally {
      busy = false;
      pullStereo(false);
      render(true);
    }
  }

  /**
   * The official channel switch (`oZ`): L or R from L+R edits the channels apart (the L/R mask); L+R from L/R makes
   * them one, asking first when they differ (the left channel then replaces the right and the preset is stored). L
   * and R while apart only change the side shown. What waits is sent first, so that nothing is lost.
   */
  async function switchChannel(next: EqChannel): Promise<void> {
    if (!stereo || !writer || next === channel || busy) return;
    if (next !== "both") side = next;
    if (next !== "both" && channel !== "both") {
      channel = next;
      showChannel();
      render(true);
      return;
    }
    if (next === "both" && channelsDiffer(stereo) && !confirm(`${t("eq.mergeTitle")}\n\n${t("eq.mergeBody")}`)) {
      channelToggle.select(channel);
      return;
    }
    await writer.sendNow();
    channel = next;
    await runDevice(async () => actions.setSeparate?.(next !== "both"));
    channel = stereo?.separate ? side : "both";
    showChannel();
    render(true);
  }

  function problem(): string | null {
    if (!inLimits(draft.preampDb, spec.preampDb)) return t("eq.problemPreamp", { min: spec.preampDb.min, max: spec.preampDb.max });
    for (const [i, b] of draft.bands.entries()) {
      if (!inLimits(b.freqHz, spec.freqHz)) return t("eq.problemFreq", { band: i + 1, min: fMin, max: fMax });
      if (!inLimits(b.gainDb, spec.gainDb)) return t("eq.problemGain", { band: i + 1, min: spec.gainDb.min, max: spec.gainDb.max });
      if (!inLimits(b.q, spec.q)) return t("eq.problemQ", { band: i + 1, min: spec.q.min, max: spec.q.max });
    }
    return null;
  }

  /** Official or user preset stored under a preset number. */
  function presetByNumber(number: number | undefined): { name: string; number: number; eq: Eq } | undefined {
    if (number === undefined) return undefined;
    const official = spec.presets.find((p) => p.eq.preset === number);
    if (official) return { name: official.name, number, eq: official.eq };
    const user = userPresets.find((p) => p.index === number);
    return user && { name: user.name, number, eq: user.eq };
  }

  /**
   * How an EQ is called, going by its preset number as the official tool does: the preset's name,
   * "(edited)" when the values differ from it, or the bare number when no preset here has it.
   */
  function eqName(eq: Eq): string {
    const preset = presetByNumber(eq.preset);
    if (preset) return sameEq(preset.eq, eq) ? preset.name : t("eq.nameEdited", { name: preset.name });
    if (eq.preset !== undefined) return t("eq.nameCustom", { index: eq.preset });
    return spec.presets.find((p) => sameEq(p.eq, eq))?.name ?? t("eq.nameUnsaved");
  }

  function renderPresets(): void {
    const preset = presetByNumber(draft.preset);
    const selected = preset && sameEq(preset.eq, draft) ? String(preset.number) : "";
    const option = (number: number | undefined, label: string) =>
      el("option", { value: String(number), textContent: label, selected: String(number) === selected });
    presetSelect.replaceChildren(
      el("option", { value: "", textContent: eqName(draft), disabled: true, hidden: selected !== "", selected: selected === "" }),
      el("optgroup", { label: t("eq.official") }, ...spec.presets.map((p) => option(p.eq.preset, p.name))),
      el("optgroup", { label: t("eq.myPresets") }, ...userPresets.map((p) => option(p.index, `${p.name} (#${p.index})`))),
    );
  }

  /** Redraws. `inputs` also rewrites every input field (skipped while the user is typing). */
  function isEdited(): boolean {
    // A different preset number counts as a change too: applying writes it to the device.
    return device !== undefined && (!sameEq(draft, device) || (draft.preset !== undefined && draft.preset !== device.preset));
  }

  function render(inputs: boolean): void {
    const known = device !== undefined;
    const edited = isEdited();
    const invalid = problem();
    const typing = (input: HTMLInputElement) => !inputs && document.activeElement === input;

    columns.forEach((c, i) => {
      const b = draft.bands[i];
      if (mode === "gain") {
        Object.assign(c.slider, { min: String(spec.gainDb.min), max: String(spec.gainDb.max), step: "0.1" });
        Object.assign(c.value, { min: String(spec.gainDb.min), max: String(spec.gainDb.max), step: "0.1" });
        if (!typing(c.slider)) c.slider.value = String(b.gainDb);
        if (!typing(c.value)) c.value.value = String(round(b.gainDb, 2));
      } else {
        Object.assign(c.slider, { min: "0", max: String(Q_STEPS), step: "1" });
        Object.assign(c.value, { min: String(spec.q.min), max: String(spec.q.max), step: "0.01" });
        if (!typing(c.slider)) c.slider.value = String(qToSlider(b.q));
        if (!typing(c.value)) c.value.value = String(round(b.q, 2));
      }
      showFill(c.slider);
      c.filter.value = filterOf(b);
      if (!typing(c.freq)) c.freq.value = String(b.freqHz);
      c.unit.textContent = t(mode === "gain" ? "eq.unitGain" : "eq.unitQ");
    });
    rows.forEach((r, i) => {
      const b = draft.bands[i];
      if (!typing(r.freq)) r.freq.value = String(b.freqHz);
      if (!typing(r.gain)) r.gain.value = String(round(b.gainDb, 2));
      if (!typing(r.gainSlider)) r.gainSlider.value = String(b.gainDb);
      if (!typing(r.q)) r.q.value = String(round(b.q, 2));
      r.filter.value = filterOf(b);
    });
    preampSlider.value = String(draft.preampDb);
    preampValue.value = String(draft.preampDb);

    viewToggle.select(view);
    modeToggle.select(mode);
    root.classList.toggle("q-mode", mode === "q");
    modeToggle.root.hidden = view !== "sliders";
    slidersView.hidden = view !== "sliders";
    table.hidden = view !== "table";
    if (!devicePresets) renderPresets();
    // On devices that keep their own presets only a user preset with the EQ on can be edited.
    const on = isOn();
    const off = eqOn === 0;
    const canEdit = !devicePresets || (on && editable(devicePreset));
    // Nothing to read, rather than not read yet: the EQ is off or a preset without readable values is on.
    const unreadable = !known && noEq && eqOn !== undefined && !canEdit;

    // TOPPING PEQ: a live EQ is written at once, so it is locked whenever the device would not take a write.
    locked = writer ? actions.unavailable?.() : undefined;
    const writable = canEdit && locked === undefined;
    for (const input of root.querySelectorAll<HTMLInputElement | HTMLSelectElement>("input, select")) {
      input.disabled = !known || busy || !writable;
    }
    importInput.disabled = false;
    const bandsOn = stereo ? channelOf(stereo, channel).on : [];
    columns.forEach((c, i) => {
      c.on.checked = bandsOn[i] ?? true;
      c.root.classList.toggle("off", bandsOn[i] === false);
    });
    rows.forEach((r, i) => {
      r.on.checked = bandsOn[i] ?? true;
      r.tr.classList.toggle("off", bandsOn[i] === false);
    });
    channelToggle.select(channel);
    for (const button of channelToggle.root.querySelectorAll("button")) button.disabled = !known || busy || !writable;
    const cannotDelete = devicePreset === undefined ? undefined : actions.deletePreset?.unavailable(devicePreset);
    deleteDeviceButton.disabled = devicePreset === undefined || busy || cannotDelete !== undefined;
    deleteDeviceButton.title = cannotDelete === undefined ? "" : coreText(cannotDelete);
    eqSwitch.checked = eqOn === 1;
    eqSwitch.disabled = eqOn === undefined || busy;
    nameOptions();
    deviceSelect.value = devicePreset === undefined ? "" : String(devicePreset);
    renameButton.disabled = devicePreset === undefined || busy || actions.presetName?.(devicePreset) === undefined;
    const cannotCreate = actions.createPreset?.unavailable();
    createButton.disabled = busy || cannotCreate !== undefined;
    createButton.title = cannotCreate === undefined ? "" : coreText(cannotCreate);
    unknownPreset.hidden = devicePreset !== undefined;
    // As the official app, presets are chosen only with the EQ on.
    // TOPPING PEQ: unless choosing one turns the EQ on, as the official selector does (`EqEditing.presetTurnsOn`).
    deviceSelect.disabled = devicePreset === undefined || (!on && !pickTurnsOn) || busy;
    // Shown once the EQ is known to be off (its values may never be read then), or on a built-in preset.
    hint.hidden = !devicePresets || !(off || ((known || unreadable) && on && !canEdit));
    hint.textContent = off ? offHint : t("eq.hintReadOnly", { names: userPresetNames });
    // TOPPING PEQ: why a live EQ cannot be written now (the sample rate, the device's state).
    if (writer && known && on && canEdit && locked !== undefined) {
      hint.hidden = false;
      hint.textContent = coreText(locked);
    }
    const currentPreset = currentUser();
    saveButton.disabled = !known || busy || !currentPreset || sameEq(currentPreset.eq, draft) || invalid !== null;
    saveAsButton.disabled = !known || busy || invalid !== null;
    deleteButton.disabled = !known || busy || !currentPreset;
    exportButton.disabled = userPresets.length === 0;
    applyButton.disabled = !edited || invalid !== null || busy || !canEdit;
    revertButton.disabled = !edited || busy;
    flatButton.disabled = !known || busy || !writable;
    // TOPPING PEQ: a live EQ has nothing to apply; the official reset stands for "Flat".
    applyButton.hidden = writer !== null;
    revertButton.hidden = writer !== null;
    flatButton.textContent = t(writer ? "eq.reset" : "eq.flat");
    status.textContent = !known
      ? unreadable
        ? t("eq.statusOnDevice", { name: off ? t("eq.statusOff") : presetLabel(devicePreset) })
        : off
          ? t("eq.statusOff")
          : t("eq.statusReading")
      : writer && !writer.idle()
        ? t("eq.statusWriting")
        : edited
          ? t("eq.statusEdited")
          : t("eq.statusOnDevice", { name: devicePresets ? presetLabel(devicePreset) : eqName(device!) });
    if (invalid) message.textContent = invalid;
    else if (problemShown !== null && message.textContent === problemShown) message.textContent = "";
    problemShown = invalid;
    chart.classList.toggle("edited", edited && !invalid);
    // TOPPING PEQ: the curve as the shown channel sounds (bands that are off flat), and the official clipping warning
    // when it goes above 0 dB (`editor.js:6371`).
    const shown = known && stereo ? audible(device!, bandsOn) : device;
    devicePath.setAttribute("d", shown ? pathFor(shown) : "");
    draftPath.setAttribute("d", !invalid && edited ? pathFor(draft) : "");
    clipping.hidden = !(editing?.clippingWarning && shown && clips(shown, spec.sampleRateHz, freqs));
  }

  /** Whether the response goes above 0 dB anywhere drawn (the official warning's test, `db > 1e-6`). */
  render(true);
  return {
    root,
    show(eq) {
      // TOPPING PEQ: a live EQ takes the driver's two-channel EQ, unless edits are still on their way (the official
      // editor holds the device's reports back meanwhile). Another preset drops what waits.
      if (writer) {
        noEq = eq === undefined;
        const switched = eq !== undefined && stereo !== undefined && eq.preset !== stereo.left.preset;
        if (switched || eq === undefined) writer.cancel();
        if (switched || eq === undefined || writer.idle()) pullStereo(switched || stereo === undefined);
        if (!eq) draft = flat();
        render(true);
        return;
      }
      // Another device preset was chosen: its values replace any edits.
      const switched = devicePresets !== null && eq !== undefined && device !== undefined && eq.preset !== device.preset;
      const editing = device !== undefined && !sameEq(draft, device) && !switched;
      if (busy) readBack = true;
      device = eq ? clone(eq) : undefined;
      noEq = eq === undefined;
      if (eq && !editing) draft = clone(eq);
      // A device preset without values to show: the editor goes back to flat rather than keep the values
      // of the preset before it.
      else if (!eq && devicePresets) draft = flat();
      render(true);
    },
    showSetting(key, value) {
      if (key === "eq_enabled") eqOn = value;
      else if (key === "eq_preset") devicePreset = value;
      // TOPPING PEQ: any setting may lock or unlock a live EQ (the sample rate, standby …).
      else if (!writer || actions.unavailable?.() === locked) return;
      render(true);
    },
    hasUnappliedEdits() {
      return isEdited() || (writer !== null && !writer.idle());
    },
    flush() {
      return writer && stereo ? writer.finish() : Promise.resolve();
    },
  };
}
