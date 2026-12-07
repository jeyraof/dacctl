import type { Choice, SettingSpec, UnsupportedModelInfo } from "../wasm/dacctl_wasm.js";
import { type Lang, lang } from "./i18n.ts";

/**
 * The core's own words in the page's language. The core labels settings and choices and explains the
 * unsupported models in English only (`models()`, `unsupportedModels()`); the web app translates them
 * here by stable keys and shows the core's English for anything missing. `test/core-text.test.ts` lists
 * every setting, choice and unsupported model of the wasm data and fails while one lacks Korean, so a
 * new model cannot ship half translated.
 *
 * Names stay as they are in every language: the choices of the settings in `NAMED_CHOICES` (the maker's
 * digital filter and EQ preset names, mode codes and levels in dB), like model and brand names. Ordinary
 * words (levels, on and off, times, colours, languages) are translated.
 */

/** A translation, or, for a key that models label differently, translations by the core's English label. */
type Label = string | Readonly<Record<string, string>>;

/** Settings by key (`SettingSpec.key`). */
const SETTINGS_KO: Readonly<Record<string, Label>> = {
  volume: "볼륨",
  balance: "채널 밸런스",
  gain: { Gain: "게인", "Gain Level": "게인 레벨", "AMP Gain": "앰프 게인", "RCA Gain": "RCA 게인" },
  dac_gain: "DAC 게인",
  digital_filter: "디지털 필터",
  dsd_filter: "DSD 필터",
  hp_filter: "HP 필터",
  pcm_trim: "PCM 트림",
  pcm_dsd_volume_match: "PCM/DSD 볼륨 맞춤",
  dac_mode: "DAC 모드",
  dre: "DRE 다이내믹 레인지",
  amp_mode: { "Work Mode": "작동 모드", "DAC Analog Supply": "DAC 아날로그 전원" },
  op_voltage: "앰프 OP 전압",
  coaxial_output: "동축 출력",
  screen_off_key_lock: "화면이 꺼지면 볼륨 노브 잠금",
  screen_rotation: "화면 회전",
  screen_timeout: "화면 꺼짐 시간",
  screen_brightness: "화면 밝기",
  output: "출력",
  device_language: "장치 언어",
  theme_color: "장치 테마 색상",
  theme_mode: "테마 모드",
  mic_input: { Recording: "녹음", Mic: "마이크" },
  mic_gain: "마이크 게인",
  eq_enabled: "EQ",
  eq_preset: "EQ 프리셋",
  upsampling: "업샘플링",
  led: "LED 표시등",
  mic_volume: "마이크 볼륨",
  mic_monitor: "마이크 모니터링",
  mic_noise_reduction: "마이크 노이즈 감소",
};

/** Settings whose choices are names, shown as the core labels them in every language. */
export const NAMED_CHOICES: ReadonlySet<string> = new Set(["digital_filter", "dsd_filter", "dac_mode", "pcm_trim", "eq_preset"]);

/**
 * Choices of the other settings by choice key (`Choice.key`), shared by the settings that offer the same
 * choice; `<setting key>.<choice key>` gives one setting its own word.
 */
const CHOICES_KO: Readonly<Record<string, Label>> = {
  low: "낮음",
  mid: "중간",
  high: "높음",
  off: "끔",
  on: "켬",
  optimized: "최적화",
  normal: "기본",
  flipped: "180° 뒤집기",
  "10s": "10초",
  "20s": "20초",
  "30s": "30초",
  "5s": "5초",
  "15s": "15초",
  "60s": "60초",
  "2min": "2분",
  "30min": "30분",
  "60min": "60분",
  po: "PO (헤드폰)",
  rca: "RCA 출력",
  all: "ALL (모두)",
  lo: "LO (라인 출력)",
  always_on: "항상 켜짐",
  tube: "진공관",
  class_ab: "AB급",
  class_h: "H급",
  english: "영어",
  chinese: "중국어",
  japanese: "일본어",
  pink: "분홍",
  gold: "금색",
  yellow: "노랑",
  green: "초록",
  cyan: "청록",
  blue: "파랑",
  purple: "보라",
  static: "정적",
  dynamic: "동적",
};

/**
 * The unsupported models' summary and reason, by the core's English summary, which the models with the
 * same reason share. `from` is the English reason the Korean was written from: when the core's reason
 * changes, the reason shows in English until it is translated again.
 */
const UNSUPPORTED_KO: Readonly<Record<string, { summary: string; reason: string; from: string }>> = {
  "Writes DAC registers": {
    summary: "DAC 레지스터 직접 쓰기",
    reason: "공식 앱이 DAC 레지스터에 값을 직접 쓰고 설정을 읽어 오지 않아요. DACctl은 레지스터 명령을 보내지 않아요.",
    from: "Its official app writes raw DAC registers and never reads settings back. DACctl sends no register commands.",
  },
  "Needs NiceHCK's server": {
    summary: "NiceHCK 서버 필요",
    reason: "USB ID, 기능, EQ 범위가 NiceHCK 온라인 서비스에만 있어요. DACctl은 그 서비스를 쓰지 않아요.",
    from: "Its USB ids, features and EQ limits exist only in NiceHCK's online service, which DACctl doesn't use.",
  },
  "Web Serial, not USB HID": {
    summary: "USB HID가 아닌 Web Serial",
    reason: "공식 앱이 USB HID가 아니라 Web Serial로 제어해요. DACctl은 USB HID만 써요.",
    from: "Its official app controls it over Web Serial, not USB HID, which is all DACctl speaks.",
  },
  "Bluetooth settings only": {
    summary: "블루투스 설정 전용",
    reason: "EQ가 없는 USB 블루투스 송신기예요. 공식 앱은 블루투스 설정만 바꾸고, 그 명령은 DACctl이 보내지 않아요.",
    from: "A USB Bluetooth transmitter with no EQ. Its app only sets Bluetooth options, via commands DACctl doesn't send.",
  },
  "Gaming EQ unsupported": {
    summary: "게이밍 EQ 미지원",
    reason: "게임·시네마 프리셋과 효과가 있는 게이밍 EQ라서 DACctl이 아직 다룰 수 없어요.",
    from: "A gaming EQ with game and cinema presets and effects that DACctl can't represent yet.",
  },
  "Picture tool only": {
    summary: "사진 변환 도구 전용",
    reason: "공식 웹앱은 장치 화면에 넣을 사진을 파일로 바꿔 줄 뿐이에요. 장치에는 아무것도 보내지 않아요.",
    from: "Its official web app only converts pictures for its screen into files. It sends nothing to the device.",
  },
  "Controls vary by mode": {
    summary: "모드마다 기능이 달라짐",
    reason: "공식 앱이 볼륨과 게인을 바꾸지 않아요. EQ와 마이크 스위치는 장치를 다시 연결하게 하는 모드에 따라 달라져요.",
    from: "Its official app sets no volume or gain. Its EQ and mic switches depend on modes that reconnect it.",
  },
};

/** The core's warnings (`Update.warning`), matched by their English wording, with the Korean to fill. */
const WARNINGS_KO: readonly { pattern: RegExp; ko: (...groups: string[]) => string }[] = [
  {
    pattern: /^The device reports (\d+) EQ bands, but dacctl expects (\d+) for the (.+), so it leaves the EQ alone\. Please report this\.$/,
    ko: (count, expected, model) =>
      `장치는 EQ 밴드가 ${count}개라고 알려 왔지만 dacctl은 ${model}에 ${expected}개를 예상해서 EQ를 건드리지 않아요. 이 내용을 보고해 주세요.`,
  },
  {
    pattern: /^Excessive volume may cause hearing loss\. Please protect your ears\.$/,
    ko: () => "볼륨이 너무 크면 청력이 손상될 수 있어요. 귀를 보호해 주세요.",
  },
  {
    pattern:
      /^The device reports (\d+) EQ modes \((\d+) built-in\), but dacctl expects (\d+) \((\d+) built-in\) for the (.+), so it leaves the EQ alone\. Please report this\.$/,
    ko: (total, builtIn, expected, expectedBuiltIn, model) =>
      `장치는 EQ 모드가 ${total}개(내장 ${builtIn}개)라고 알려 왔지만 dacctl은 ${model}에 ${expected}개(내장 ${expectedBuiltIn}개)를 예상해서 EQ를 건드리지 않아요. 이 내용을 보고해 주세요.`,
  },
  {
    pattern: /^The (.+)'s (.+) uses filters or more bands than dacctl can edit, so dacctl leaves its EQ alone\. Please report this\.$/,
    ko: (model, preset) =>
      `${model}의 ${preset}에 dacctl이 편집할 수 없는 필터나 밴드가 있어서 그 EQ를 건드리지 않아요. 이 내용을 보고해 주세요.`,
  },
  {
    pattern:
      /^The device reports (\d+) EQ modes \((\d+) built-in\), but dacctl expects (\d+) to (\d+) \((\d+) built-in\) for the (.+), so it leaves the EQ alone\. Please report this\.$/,
    ko: (total, builtIn, min, max, expectedBuiltIn, model) =>
      `장치는 EQ 모드가 ${total}개(내장 ${builtIn}개)라고 알려 왔지만 dacctl은 ${model}에 ${min}~${max}개(내장 ${expectedBuiltIn}개)를 예상해서 EQ를 건드리지 않아요. 이 내용을 보고해 주세요.`,
  },
  {
    pattern:
      /^The (.+)'s (.+) has bands dacctl cannot edit \(filters or values outside the official ranges\), so dacctl leaves its EQ alone\. Please report this\.$/,
    ko: (model, preset) =>
      `${model}의 ${preset}에 dacctl이 편집할 수 없는 밴드(필터나 공식 범위 밖의 값)가 있어서 그 EQ를 건드리지 않아요. 이 내용을 보고해 주세요.`,
  },
  {
    pattern: /^The (.+) reads back other values than dacctl wrote, so dacctl stopped the change\. Please report this\.$/,
    ko: (model) => `${model}에서 다시 읽은 값이 dacctl이 쓴 값과 달라서 변경을 멈췄어요. 이 내용을 보고해 주세요.`,
  },
  {
    pattern: /^The (.+) answered with status (\d+) instead of 0, so dacctl stopped the change\. Please report this\.$/,
    ko: (model, status) => `${model}의 응답 상태가 0이 아니라 ${status}여서 변경을 멈췄어요. 이 내용을 보고해 주세요.`,
  },
  {
    pattern: /^The (.+) reports that it is in its boot \(firmware update\) mode\. dacctl does not work with it in that mode\.$/,
    ko: (model) => `${model}에서 부트(펌웨어 업데이트) 모드라고 알려 왔어요. 이 모드에서는 dacctl이 장치를 다루지 않아요.`,
  },
  {
    pattern: /^In LO mode the RCA output is at maximum volume\.$/,
    ko: () => "LO 모드에서는 RCA 출력이 최대 볼륨이에요.",
  },
];

function lookup(label: Label | undefined, english: string): string | undefined {
  return typeof label === "object" ? label[english] : label;
}

/** A setting's label in Korean, or `undefined` if it has none. */
export function koreanSettingLabel(spec: Pick<SettingSpec, "key" | "label">): string | undefined {
  return lookup(SETTINGS_KO[spec.key], spec.label);
}

/** A choice's label in Korean (a name stays as it is), or `undefined` if it has none. */
export function koreanChoiceLabel(settingKey: string, choice: Pick<Choice, "key" | "label">): string | undefined {
  if (NAMED_CHOICES.has(settingKey)) return choice.label;
  return lookup(CHOICES_KO[`${settingKey}.${choice.key}`] ?? CHOICES_KO[choice.key], choice.label);
}

/** An unsupported model's summary and reason in Korean, or `undefined` if they have none (or an outdated one). */
export function koreanUnsupported(model: Pick<UnsupportedModelInfo, "summary" | "reason">): { summary: string; reason: string } | undefined {
  const found = UNSUPPORTED_KO[model.summary];
  return found && found.from === model.reason ? { summary: found.summary, reason: found.reason } : undefined;
}

/** A setting's label in the page's language. */
export function settingLabel(spec: Pick<SettingSpec, "key" | "label">, language: Lang = lang): string {
  return (language === "ko" && koreanSettingLabel(spec)) || spec.label;
}

/** A choice's label in the page's language. */
export function choiceLabel(settingKey: string, choice: Pick<Choice, "key" | "label">, language: Lang = lang): string {
  return (language === "ko" && koreanChoiceLabel(settingKey, choice)) || choice.label;
}

/** An unsupported model's summary and reason in the page's language. */
export function unsupportedText(
  model: Pick<UnsupportedModelInfo, "summary" | "reason">,
  language: Lang = lang,
): { summary: string; reason: string } {
  return (language === "ko" && koreanUnsupported(model)) || { summary: model.summary, reason: model.reason };
}

/** A warning from the core in the page's language; one it doesn't know stays in English. */
export function warningText(text: string, language: Lang = lang): string {
  if (language !== "ko") return text;
  for (const { pattern, ko } of WARNINGS_KO) {
    const match = pattern.exec(text);
    if (match) return ko(...match.slice(1));
  }
  return text;
}
