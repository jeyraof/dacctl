import type { ActionSpec, Choice, SettingSpec } from "../wasm/dacctl_wasm.js";
import { actionLabel, choiceLabel, settingLabel } from "./core-text.ts";
import { t } from "./i18n.ts";

/** One setting row. The control stays disabled until the device has reported a value. */
export interface Control {
  readonly key: string;
  readonly root: HTMLElement;
  /** Shows a value from the device. `undefined` means unknown. */
  show(value: number | undefined): void;
  /**
   * Greys the control out while the device would not take a change (`reason`, its tooltip and, when `inline`, a
   * line under its label), and the choices `choiceUnavailable` names (tooltip only). `undefined`: available.
   * A reason most controls share is said once above them instead (`sharedReason`, `inline` false).
   */
  lock(reason: string | undefined, choiceUnavailable?: (value: number) => boolean, inline?: boolean): void;
}

type OnChange = (value: number) => void;

/** Options of a control that the driver decides. */
export interface ControlOptions {
  /**
   * The value one −/+ step from `value` as the device steps it (`Driver.step`), or `undefined` for the setting's
   * own step. Ranges with this get −/+ buttons.
   */
  step?(value: number, up: boolean): number | undefined;
}

/** Minimum gap between writes while a slider is being dragged (docs/protocols/ibasso/hid8.md). */
const SLIDER_INTERVAL_MS = 100;

/** Sliders written only when released, as the vendor app does (each write also commits the DAC). */
const COMMIT_ON_RELEASE = new Set(["mic_gain"]);

/**
 * Choices whose labels add up to at most this many characters render as buttons, others as a menu.
 * Counted in the core's English labels, so a setting looks the same in every language.
 */
const SEGMENTED_MAX_CHARS = 30;

let nextId = 0;

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  props: Partial<HTMLElementTagNameMap[K]> = {},
  ...children: (Node | string)[]
): HTMLElementTagNameMap[K] {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children);
  return node;
}

export function createControl(spec: SettingSpec, onChange: OnChange, options: ControlOptions = {}): Control {
  switch (spec.kind.type) {
    case "range":
      return rangeControl(spec, spec.kind, onChange, options);
    case "toggle":
      return toggleControl(spec, onChange);
    case "choice":
      return spec.kind.choices.reduce((n, c) => n + c.label.length, 0) <= SEGMENTED_MAX_CHARS
        ? segmentedControl(spec, spec.kind.choices, onChange)
        : selectControl(spec, spec.kind.choices, onChange);
    case "mask":
      return maskControl(spec, spec.kind.bits, spec.kind.minSet, onChange);
    case "status":
      return statusControl(spec);
  }
}

/**
 * The lock reason to say once above the settings rather than in every card: the one most of `reasons` give (one
 * per control, `undefined` when it is free), when at least half of them and two or more do. Such a reason locks
 * the whole device: standby, busy in its menu, still sending its state after connecting.
 */
export function sharedReason(reasons: readonly (string | undefined)[]): string | undefined {
  const counts = new Map<string, number>();
  for (const reason of reasons) if (reason !== undefined) counts.set(reason, (counts.get(reason) ?? 0) + 1);
  let most: [string, number] | undefined;
  for (const entry of counts) if (!most || entry[1] > most[1]) most = entry;
  return most && most[1] >= 2 && most[1] * 2 >= reasons.length ? most[0] : undefined;
}

/** A lock reason shown as a sentence of its own: capitalized, with a full stop. */
export function reasonSentence(text: string): string {
  const sentence = text.charAt(0).toUpperCase() + text.slice(1);
  return /[.!?…]$/.test(sentence) ? sentence : `${sentence}.`;
}

/**
 * Marks a control's card as locked: greyed out, with the reason as its tooltip and, when `inline`, as a line
 * under its label, which touch screens show as well.
 */
function markLocked(root: HTMLElement, reason: string | undefined, inline = true): void {
  root.classList.toggle("locked", reason !== undefined);
  if (reason === undefined) root.removeAttribute("title");
  else root.title = reason;
  const note = root.querySelector<HTMLElement>(".setting-reason");
  if (!note) return;
  const shown = inline && reason !== undefined;
  note.hidden = !shown;
  note.textContent = shown ? reasonSentence(reason) : "";
}

/** A card's head: its label, and under it why the control is locked (`markLocked`). */
function head(label: HTMLElement): HTMLElement {
  return el("div", { className: "setting-head" }, label, el("small", { className: "setting-reason", hidden: true }));
}

function row(spec: SettingSpec, id: string, wide = false): HTMLElement {
  const root = el("div", { className: wide ? "setting wide" : "setting" });
  root.dataset.key = spec.key;
  root.append(head(el("label", { className: "setting-label", htmlFor: id }, settingLabel(spec))));
  return root;
}

/** A range value in its unit: `value / 10^decimals`, the symbol, and a sign for signed ranges. */
function formatRange(spec: SettingSpec, value: number): string {
  const { symbol, decimals } = spec.unit;
  const shown = (v: number) => `${Number((v / 10 ** decimals).toFixed(decimals))}${symbol ? ` ${symbol}` : ""}`;
  if (spec.key === "balance" || spec.key === "opt_balance") {
    return value === 0 ? t("setting.centre") : t(value < 0 ? "setting.left" : "setting.right", { value: shown(Math.abs(value)) });
  }
  const signed = spec.kind.type === "range" && spec.kind.min < 0 && value > 0;
  return `${signed ? "+" : ""}${shown(value)}`;
}

function rangeControl(
  spec: SettingSpec,
  { min, max, step }: { min: number; max: number; step: number },
  onChange: OnChange,
  options: ControlOptions,
): Control {
  const id = `setting-${nextId++}`;
  const root = row(spec, id, true);
  const input = el("input", { id, type: "range", min: String(min), max: String(max), step: String(step) });
  const output = el("output", { className: "range-value" });
  output.setAttribute("for", id);
  const range = el("div", { className: "range" }, input, output);
  root.append(range);
  let locked = false;
  let known: number | undefined;
  // −/+ buttons that step as the device's own buttons do (`Driver.step`).
  const steppers = options.step
    ? ([false, true] as const).map((up) => {
        const button = el("button", { type: "button", className: "range-step", textContent: up ? "+" : "−" });
        button.setAttribute("aria-label", t(up ? "setting.stepUp" : "setting.stepDown", { setting: settingLabel(spec) }));
        button.addEventListener("click", () => {
          if (known === undefined) return;
          const next = Math.min(max, Math.max(min, options.step?.(known, up) ?? known + (up ? step : -step)));
          if (next !== known) onChange(next);
        });
        return button;
      })
    : [];
  if (steppers.length > 0) range.prepend(steppers[0]);
  if (steppers.length > 1) input.after(steppers[1]);

  // Trailing throttle: at most one write per interval while dragging, and always the final value.
  let dragging = false;
  let lastSent = 0;
  let lastValue: number | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const flush = () => {
    clearTimeout(timer);
    timer = undefined;
    const value = Number(input.value);
    if (value === lastValue) return;
    lastSent = Date.now();
    lastValue = value;
    onChange(value);
  };
  input.addEventListener("input", () => {
    dragging = true;
    output.value = formatRange(spec, Number(input.value));
    if (COMMIT_ON_RELEASE.has(spec.key)) return;
    if (timer === undefined) timer = setTimeout(flush, Math.max(0, lastSent + SLIDER_INTERVAL_MS - Date.now()));
  });
  input.addEventListener("change", () => {
    dragging = false;
    flush();
  });

  const enable = () => {
    input.disabled = known === undefined || locked;
    for (const [i, button] of steppers.entries()) {
      button.disabled = input.disabled || known === (i === 0 ? min : max);
    }
  };
  return {
    key: spec.key,
    root,
    show(value) {
      known = value;
      enable();
      if (value === undefined) {
        output.value = "—";
      } else if (!dragging) {
        lastValue = value;
        input.value = String(value);
        output.value = formatRange(spec, value);
      }
    },
    lock(reason, _choiceUnavailable, inline) {
      locked = reason !== undefined;
      markLocked(root, reason, inline);
      enable();
    },
  };
}

function toggleControl(spec: SettingSpec, onChange: OnChange): Control {
  const id = `setting-${nextId++}`;
  const root = row(spec, id);
  const input = el("input", { id, type: "checkbox", className: "switch" });
  input.setAttribute("role", "switch");
  input.addEventListener("change", () => onChange(input.checked ? 1 : 0));
  root.append(input);
  let known: number | undefined;
  let locked = false;
  return {
    key: spec.key,
    root,
    show(value) {
      known = value;
      input.disabled = value === undefined || locked;
      input.checked = value === 1;
    },
    lock(reason, _choiceUnavailable, inline) {
      locked = reason !== undefined;
      markLocked(root, reason, inline);
      input.disabled = known === undefined || locked;
    },
  };
}

function segmentedControl(spec: SettingSpec, choices: Choice[], onChange: OnChange): Control {
  const id = `setting-${nextId++}`;
  const root = row(spec, id);
  const group = el("div", { className: "segmented", id });
  group.setAttribute("role", "radiogroup");
  const inputs = choices.map((choice) => {
    const input = el("input", { type: "radio", name: id, value: String(choice.value) });
    input.addEventListener("change", () => input.checked && onChange(choice.value));
    group.append(el("label", {}, input, el("span", {}, choiceLabel(spec.key, choice))));
    return input;
  });
  root.append(group);
  keepPlaced(root, group);
  let known: number | undefined;
  let locked = false;
  let off: (value: number) => boolean = () => false;
  const enable = () => {
    for (const [i, input] of inputs.entries()) input.disabled = known === undefined || locked || off(choices[i].value);
  };
  return {
    key: spec.key,
    root,
    show(value) {
      known = value;
      for (const input of inputs) input.checked = input.value === String(value);
      enable();
    },
    lock(reason, choiceUnavailable, inline) {
      locked = reason !== undefined;
      off = choiceUnavailable ?? (() => false);
      markLocked(root, reason, inline);
      enable();
    },
  };
}

/**
 * How a segmented control's card sits in the settings grid so that all its buttons show on one line: the
 * number of columns it spans (1, like every card, wherever the buttons fit), or the whole row (`row`). When
 * even the whole row is too narrow, the card takes it and the buttons wrap onto more lines (`wrap`).
 */
export type SegmentedFit = number | "row" | "wrap";

/** The settings grid as laid out, in px: its resolved columns (`grid-template-columns`), content width and column gap. */
export interface GridBox {
  readonly tracks: string;
  readonly width: number;
  readonly gap: number;
}

/** Slack for sub-pixel layout, in px. */
const FIT_SLACK = 0.5;

/**
 * The fit of segmented buttons `buttons` px wide on one line, in a card with `inset` px of horizontal padding
 * and border: the fewest columns that hold them, so the grid is left with as few gaps as it can. Every column
 * of the grid counts, also those that `auto-fit` left empty (`0px`): a wider card fills them, which narrows
 * the other cards to one column each.
 */
export function segmentedFit(buttons: number, grid: GridBox, inset: number): SegmentedFit {
  const columns = Math.max(1, grid.tracks.split(" ").filter((track) => track.endsWith("px")).length);
  const column = (grid.width - (columns - 1) * grid.gap) / columns;
  for (let span = 1; span <= columns; span++) {
    if (buttons <= span * column + (span - 1) * grid.gap - inset + FIT_SLACK) return span > 1 && span === columns ? "row" : span;
  }
  return "wrap";
}

/** Setting rows with segmented controls, to their button groups, placed by `placeSegmented`. */
const segmentedRows = new Map<HTMLElement, HTMLElement>();
let resizes: ResizeObserver | undefined;
let placing = 0;

/**
 * Places a segmented control by `segmentedFit`, again whenever its card (window, sidebar) or its buttons
 * (fonts) change size.
 */
function keepPlaced(root: HTMLElement, group: HTMLElement): void {
  resizes ??= new ResizeObserver(() => {
    // In the next frame: resizing cards from the observer's own callback would make it report a loop.
    placing ||= requestAnimationFrame(() => {
      placing = 0;
      placeSegmented();
    });
  });
  segmentedRows.set(root, group);
  resizes.observe(root);
  resizes.observe(group);
}

function placeSegmented(): void {
  const shown: { root: HTMLElement; group: HTMLElement; grid: HTMLElement }[] = [];
  for (const [root, group] of segmentedRows) {
    const grid = root.parentElement;
    if (!root.isConnected) {
      segmentedRows.delete(root);
      resizes?.unobserve(root);
      resizes?.unobserve(group);
    } else if (grid && root.getClientRects().length > 0) {
      shown.push({ root, group, grid });
    }
  }
  // All measured in one layout, on one line in a single column, then placed.
  for (const { root } of shown) {
    root.style.gridColumn = "";
    delete root.dataset.fit;
  }
  const fits = shown.map(({ root, group, grid }) => {
    const border = group.offsetWidth - group.clientWidth;
    const buttons = [...group.children].reduce((sum, label) => sum + label.getBoundingClientRect().width, border);
    const style = getComputedStyle(grid);
    const width = grid.getBoundingClientRect().width - insetX(style);
    const box = { tracks: style.gridTemplateColumns, width, gap: parseFloat(style.columnGap) || 0 };
    return segmentedFit(buttons, box, insetX(getComputedStyle(root)));
  });
  shown.forEach(({ root }, i) => {
    const fit = fits[i];
    if (fit === 1) return;
    // The whole row by its lines rather than a count, which stays within the grid as it loses columns.
    root.style.gridColumn = typeof fit === "number" ? `span ${fit}` : "1 / -1";
    if (fit === "wrap") root.dataset.fit = fit;
  });
}

/** A box's horizontal padding and border, in px. */
function insetX(style: CSSStyleDeclaration): number {
  return [style.paddingLeft, style.paddingRight, style.borderLeftWidth, style.borderRightWidth].reduce((sum, v) => sum + parseFloat(v), 0);
}

function selectControl(spec: SettingSpec, choices: Choice[], onChange: OnChange): Control {
  const id = `setting-${nextId++}`;
  const root = row(spec, id);
  const select = el("select", { id });
  const unknown = el("option", { value: "", textContent: "—", hidden: true });
  select.append(unknown, ...choices.map((c) => el("option", { value: String(c.value), textContent: choiceLabel(spec.key, c) })));
  select.addEventListener("change", () => onChange(Number(select.value)));
  root.append(select);
  let known: number | undefined;
  let locked = false;
  return {
    key: spec.key,
    root,
    show(value) {
      known = value;
      select.disabled = value === undefined || locked;
      select.value = value === undefined ? "" : String(value);
    },
    lock(reason, choiceUnavailable, inline) {
      locked = reason !== undefined;
      markLocked(root, reason, inline);
      select.disabled = known === undefined || locked;
      for (const option of select.options) {
        if (option.value !== "") option.disabled = choiceUnavailable?.(Number(option.value)) ?? false;
      }
    },
  };
}

/**
 * A set of items (a bit mask): one check button per item. The last `minSet` checked items cannot be unchecked,
 * as the official app keeps at least one item in each set.
 */
function maskControl(spec: SettingSpec, bits: Choice[], minSet: number, onChange: OnChange): Control {
  const id = `setting-${nextId++}`;
  const root = row(spec, id, true);
  const group = el("div", { className: "mask", id });
  group.setAttribute("role", "group");
  let value: number | undefined;
  let locked = false;
  const count = (mask: number) => bits.filter((b) => (mask & b.value) !== 0).length;
  const buttons = bits.map((bit) => {
    const button = el("button", { type: "button", className: "mask-item" }, el("span", {}, choiceLabel(spec.key, bit)));
    button.addEventListener("click", () => {
      if (value === undefined) return;
      const next = value ^ bit.value;
      if (count(next) >= minSet) onChange(next);
    });
    group.append(button);
    return button;
  });
  root.append(group);
  const render = () => {
    const last = value !== undefined && count(value) <= minSet;
    for (const [i, button] of buttons.entries()) {
      const on = value !== undefined && (value & bits[i].value) !== 0;
      button.setAttribute("aria-pressed", String(on));
      button.disabled = value === undefined || locked || (on && last);
      button.title = on && last ? t("setting.keepOne") : "";
    }
  };
  return {
    key: spec.key,
    root,
    show(v) {
      value = v;
      render();
    },
    lock(reason, _choiceUnavailable, inline) {
      locked = reason !== undefined;
      markLocked(root, reason, inline);
      render();
    },
  };
}

/** A sample rate as the official TOPPING app shows one: "PCM 44.1 kHz", "DSD 2.82 MHz". */
export function sampleRateText(hz: number): string {
  if (!(hz > 0)) return "—";
  const format = hz > 768_000 ? "DSD" : "PCM";
  // MHz cut to two decimals, as the official table has them (11.28 MHz for 11 289 600 Hz).
  const rate = hz >= 1_000_000 ? `${(Math.floor(hz / 10_000) / 100).toFixed(2)} MHz` : `${(hz / 1000).toFixed(1)} kHz`;
  return `${format} ${rate}`;
}

/** A value the device reports and dacctl only shows. */
function statusControl(spec: SettingSpec): Control {
  const id = `setting-${nextId++}`;
  const root = row(spec, id);
  const output = el("output", { id, className: "status-value", value: "—" });
  root.append(output);
  return {
    key: spec.key,
    root,
    show(value) {
      if (value === undefined || spec.kind.type !== "status") {
        output.value = "—";
        return;
      }
      const status = spec.kind.status;
      if (status.type === "sample_rate") output.value = sampleRateText(value);
      else output.value = ((c) => (c ? choiceLabel(spec.key, c) : String(value)))(status.choices.find((c) => c.value === value));
    },
    lock() {},
  };
}

/** One action: a row of buttons, one per choice (or one button). */
export interface ActionControl {
  readonly key: string;
  readonly root: HTMLElement;
  /** As `Control.lock`. */
  lock(reason: string | undefined, inline?: boolean): void;
}

export function createAction(spec: ActionSpec, onAct: (value: number) => void): ActionControl {
  const root = el("div", { className: "setting action" });
  root.dataset.action = spec.key;
  root.append(head(el("span", { className: "setting-label" }, actionLabel(spec))));
  const group = el("div", { className: "action-buttons" });
  const choices = spec.choices.length > 0 ? spec.choices : [{ value: 0, key: "", label: actionLabel(spec) }];
  const buttons = choices.map((choice) => {
    const button = el("button", { type: "button", textContent: choice.key ? choiceLabel(spec.key, choice) : choice.label });
    button.addEventListener("click", () => onAct(choice.value));
    group.append(button);
    return button;
  });
  root.append(group);
  return {
    key: spec.key,
    root,
    lock(reason, inline) {
      markLocked(root, reason, inline);
      for (const button of buttons) button.disabled = reason !== undefined;
    },
  };
}
