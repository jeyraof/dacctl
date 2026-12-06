import type { Choice, SettingSpec } from "../wasm/dacctl_wasm.js";
import { choiceLabel, settingLabel } from "./core-text.ts";
import { t } from "./i18n.ts";

/** One setting row. The control stays disabled until the device has reported a value. */
export interface Control {
  readonly key: string;
  readonly root: HTMLElement;
  /** Shows a value from the device. `undefined` means unknown. */
  show(value: number | undefined): void;
}

type OnChange = (value: number) => void;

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

export function createControl(spec: SettingSpec, onChange: OnChange): Control {
  switch (spec.kind.type) {
    case "range":
      return rangeControl(spec, spec.kind, onChange);
    case "toggle":
      return toggleControl(spec, onChange);
    case "choice":
      return spec.kind.choices.reduce((n, c) => n + c.label.length, 0) <= SEGMENTED_MAX_CHARS
        ? segmentedControl(spec, spec.kind.choices, onChange)
        : selectControl(spec, spec.kind.choices, onChange);
  }
}

function row(spec: SettingSpec, id: string, wide = false): HTMLElement {
  const root = el("div", { className: wide ? "setting wide" : "setting" });
  root.dataset.key = spec.key;
  root.append(el("label", { className: "setting-label", htmlFor: id }, settingLabel(spec)));
  return root;
}

/** A range value in its unit: `value / 10^decimals`, the symbol, and a sign for signed ranges. */
function formatRange(spec: SettingSpec, value: number): string {
  const { symbol, decimals } = spec.unit;
  const shown = (v: number) => `${Number((v / 10 ** decimals).toFixed(decimals))}${symbol ? ` ${symbol}` : ""}`;
  if (spec.key === "balance") {
    return value === 0 ? t("setting.centre") : t(value < 0 ? "setting.left" : "setting.right", { value: shown(Math.abs(value)) });
  }
  const signed = spec.kind.type === "range" && spec.kind.min < 0 && value > 0;
  return `${signed ? "+" : ""}${shown(value)}`;
}

function rangeControl(
  spec: SettingSpec,
  { min, max, step }: { min: number; max: number; step: number },
  onChange: OnChange,
): Control {
  const id = `setting-${nextId++}`;
  const root = row(spec, id, true);
  const input = el("input", { id, type: "range", min: String(min), max: String(max), step: String(step) });
  const output = el("output", { className: "range-value" });
  output.setAttribute("for", id);
  root.append(el("div", { className: "range" }, input, output));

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

  return {
    key: spec.key,
    root,
    show(value) {
      input.disabled = value === undefined;
      if (value === undefined) {
        output.value = "—";
      } else if (!dragging) {
        lastValue = value;
        input.value = String(value);
        output.value = formatRange(spec, value);
      }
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
  return {
    key: spec.key,
    root,
    show(value) {
      input.disabled = value === undefined;
      input.checked = value === 1;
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
  return {
    key: spec.key,
    root,
    show(value) {
      for (const input of inputs) {
        input.disabled = value === undefined;
        input.checked = input.value === String(value);
      }
    },
  };
}

function selectControl(spec: SettingSpec, choices: Choice[], onChange: OnChange): Control {
  const id = `setting-${nextId++}`;
  const root = row(spec, id);
  const select = el("select", { id });
  const unknown = el("option", { value: "", textContent: "—", hidden: true });
  select.append(unknown, ...choices.map((c) => el("option", { value: String(c.value), textContent: choiceLabel(spec.key, c) })));
  select.addEventListener("change", () => onChange(Number(select.value)));
  root.append(select);
  return {
    key: spec.key,
    root,
    show(value) {
      select.disabled = value === undefined;
      select.value = value === undefined ? "" : String(value);
    },
  };
}
