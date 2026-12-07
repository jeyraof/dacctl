import type { ActionSpec, Choice, Confirm, Section, SettingSpec, UnsupportedModelInfo } from "../wasm/dacctl_wasm.js";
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
  balance: { "Channel Balance": "채널 밸런스", "LO / HP Balance": "LO / HP 밸런스" },
  gain: { Gain: "게인", "Gain Level": "게인 레벨", "AMP Gain": "앰프 게인", "Headphone Gain": "헤드폰 게인", "Output Level": "출력 레벨", "RCA Gain": "RCA 게인" },
  dac_gain: "DAC 게인",
  digital_filter: { "Digital Filter": "디지털 필터", "PCM Filter": "PCM 필터" },
  dsd_filter: "DSD 필터",
  hp_filter: "HP 필터",
  pcm_trim: "PCM 트림",
  pcm_dsd_volume_match: "PCM/DSD 볼륨 맞춤",
  dac_mode: "DAC 모드",
  dre: { "DRE Dynamic Range": "DRE 다이내믹 레인지", "DRE Optimization": "DRE 최적화" },
  amp_mode: { "Work Mode": "작동 모드", "DAC Analog Supply": "DAC 아날로그 전원", "DAC Output Mode": "DAC 출력 모드", "Amp Mode": "앰프 모드" },
  op_voltage: "앰프 OP 전압",
  coaxial_output: "동축 출력",
  screen_off_key_lock: "화면이 꺼지면 볼륨 노브 잠금",
  screen_rotation: "화면 회전",
  screen_timeout: { "Screen Timeout": "화면 꺼짐 시간", "Auto Screen-off Time": "화면 꺼짐 시간", Screensaver: "화면 보호기" },
  screen_brightness: "화면 밝기",
  home_screen: "기본 화면",
  ambient_light: "앰비언트 조명",
  input: "입력",
  output: { Output: "출력", "Output Selection": "출력 선택", "Output Port": "출력 포트" },
  mute: "음소거",
  polarity: "극성",
  crossfeed: "크로스피드",
  resident_display: "상시 표시",
  auto_standby: "자동 대기",
  remote_control: "리모컨",
  device_language: "장치 언어",
  theme_color: "장치 테마 색상",
  theme_mode: { "Theme Mode": "테마 모드", "Background Theme": "배경 테마" },
  mic_input: { Recording: "녹음", Mic: "마이크" },
  mic_gain: "마이크 게인",
  eq_enabled: "EQ",
  eq_preset: "EQ 프리셋",
  upsampling: "업샘플링",
  led: "LED 조명",
  mic_volume: "마이크 볼륨",
  mic_monitor: "마이크 모니터링",
  mic_noise_reduction: "마이크 노이즈 감소",
  button_function: "버튼 기능",
  power_on_volume: "전원을 켤 때 볼륨",
  auto_power_off: "자동 전원 끄기",
  // TOPPING DX1 II, in the official app's Korean words where it has them.
  power: "전원",
  line_out_mode: { "LO / OPT Fixed 0 dB": "LO / OPT 고정 0 dB", "Decode Mode": "디코드 모드", "Conversion Mode": "변환 모드", "Line Mode": "라인 모드" },
  sample_rate: "샘플레이트",
  volume_link: "볼륨 연동",
  volume_target: "볼륨 조절 대상",
  opt_balance: "OPT 밸런스",
  opt_input_mode: "OPT 입력 모드",
  peq_output_route: "PEQ 출력 라우팅",
  output_options: { "Output Selection (Normal)": "출력 선택(일반 모드)", "Output-port Range": "출력 포트 범위", "Output Options": "출력 옵션" },
  fixed_output_options: { "Output Selection (Fixed 0 dB)": "출력 선택(고정 0 dB)" },
  peq_output_route_options: "PEQ 출력 라우팅",
  pcm_filter_options: { "PCM Filter": "PCM 필터", "PCM Filter Range": "PCM 필터 범위" },
  peq_options: { "Local PEQ": "로컬 PEQ", "PEQ Configuration Range": "PEQ 구성 범위" },
  scene_options: "씬 불러오기",
  knob_function: { "Knob Single-click": "기기 노브 한 번 누르기 기능", "Knob Short-Press Function": "노브 짧게 누르기 기능", "Knob Press": "노브 누르기 기능" },
  knob_double_function: { "Knob Double-click": "기기 노브 두 번 누르기 기능", "Knob Double-Press Function": "노브 두 번 누르기 기능" },
  remote_lr_mode: "리모컨 좌우 버튼 기능",
  remote_mute_mode: "리모컨 음소거 버튼",
  mic_mute: "마이크 음소거",
  // E50 II, DX9 Discrete, DX5 II and D900, in the official app's Korean words where it has them.
  uac_mode: { "USB Audio Mode": "USB 오디오 모드", UAC: "UAC 모드" },
  bluetooth_mode: { "Bluetooth Switch": "블루투스 스위치", "Bluetooth Mode": "블루투스 모드", Bluetooth: "블루투스" },
  bluetooth_aptx: { "aptX Adaptive": "aptX Adaptive 코덱", "Bluetooth aptX": "블루투스 aptX" },
  input_options: { "Input Cycle Range": "입력 전환 범위", "Input Options": "입력 옵션", "Manual Cycle Range": "수동 전환 범위" },
  // E50 II (and DX5 II: Bluetooth Status)
  bluetooth_connected: "블루투스 연결 상태",
  adat_rate: "ADAT 샘플레이트 모드",
  adat_channel: "ADAT 수신 채널",
  key_action: "SEL 한 번 클릭",
  key_double_action: "SEL 두 번 클릭",
  remote_c1_action: "리모컨 C1",
  remote_c2_action: "리모컨 C2",
  brightness_options: "밝기 전환 범위",
  dsd_filter_options: "DSD 필터 범위",
  // DX9 Discrete, and the DX5 II where it shares a setting (official app's Korean, or Korean words where it leaves English).
  input_switch_mode: { "Input Switching Mode": "입력 전환 방식", "Switching Mode": "입력 전환 방식" },
  i2s_phase: { "IIS Phase": "IIS 위상" },
  i2s_dsd_channel: { "IIS DSD Channel": "IIS DSD 채널" },
  i2s_dsd_mute: { "DSD MUTE": "DSD 음소거" },
  volume_step: { "Volume Step": "볼륨 단계" },
  vu_meter_style: { "VU Style": "VU 스타일" },
  vu_meter_reference: { "Classic VU 0dB Level": "Classic VU 0dB 레벨" },
  level_meter: { "VU Bar": "VU 바", "Level Meter": "레벨 미터" },
  screen_mode: { Screen: "화면" },
  power_trigger: { "Power Trigger": "전원 트리거" },
  dsd_bypass: { "DSD Bypass": "DSD 바이패스" },
  volume_memory: { "Volume Memory": "볼륨 메모리" },
  eq_memory: { "PEQ Memory": "PEQ 메모리" },
  remote_button_a: { "Button A": "버튼 A" },
  remote_button_b: { "Button B": "버튼 B" },
  // DX5 II, in the official app's Korean words where it has them.
  crossfeed_options: { Crossfeed: "크로스피드" },
  screen_off_display: { "Screen-off Display": "화면 꺼짐 표시" },
  trigger_output: { "12V Trig Out": "12V 트리거 출력" },
  crossfeed_memory: { "Xfeed Memory": "Xfeed 메모리" },
  spdif_mode: { "SPDIF Mode": "SPDIF 모드" },
  dc_detect_sensitivity: { "DC Detect Sens": "DC 감지 감도" },
  // D900, in the official app's Korean words where it has them.
  screen_awake: "장치 디스플레이",
  usb_select: "USB 선택",
};

/** Settings whose choices are names, shown as the core labels them in every language. */
export const NAMED_CHOICES: ReadonlySet<string> = new Set([
  "digital_filter",
  "dsd_filter",
  "dac_mode",
  "pcm_trim",
  "eq_preset",
  "pcm_filter_options",
  "peq_options",
  "scene_options",
  "scene_recall",
  "scene_save",
  // E50 II, DX9 Discrete, DX5 II and D900
  "uac_mode",
  // E50 II
  "adat_rate",
  "adat_channel",
  "brightness_options",
  "dsd_filter_options",
  // DX9 Discrete, DX5 II and D900
  "volume_step",
  "vu_meter_reference",
  // DX5 II: the crossfeed names.
  "crossfeed_options",
]);

/** Choices that are names in every setting that offers them (output names such as "LO + HP"). */
export const NAMED_CHOICE_KEYS: ReadonlySet<string> = new Set(["lo_out", "hp_out", "opt_out", "lo_hp", "lo_opt", "hp_opt", "lo_hp_opt", "opt", "rca_se", "trs_bal", "rca_trs", "se", "bal", "se_bal", "dac", "v12", "peq", "12v"]);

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
  "1min": "1분",
  "2min": "2분",
  "5min": "5분",
  "10min": "10분",
  "30min": "30분",
  "60min": "60분",
  never: "사용 안 함",
  // Short, so that five screen-off times fit on one row.
  "screen_timeout.never": "끔",
  po: "PO (헤드폰)",
  rca: "RCA 출력",
  all: "ALL (모두)",
  lo: "LO (라인 출력)",
  always_on: "항상 켜짐",
  tube: "진공관",
  transistor: "트랜지스터",
  class_ab: "AB급",
  class_h: "H급",
  english: "영어",
  chinese: "중국어",
  japanese: "일본어",
  simplified_chinese: "중국어 간체",
  traditional_chinese: "중국어 번체",
  pink: "분홍",
  gold: "금색",
  yellow: "노랑",
  green: "초록",
  cyan: "청록",
  blue: "파랑",
  purple: "보라",
  aurora: "오로라",
  orange: "주황",
  peru: "페루",
  pea_green: "완두콩색",
  dark_khaki: "다크 카키",
  rosy_brown: "로지 브라운",
  purple_magic: "퍼플 매직",
  bean_green: "빈 그린",
  rose_brown: "로즈 브라운",
  fantasy_purple: "판타지 퍼플",
  white: "흰색",
  "crossfeed.c1": "C1 · 작은 방",
  "crossfeed.c2": "C2 · 스튜디오 룸",
  "crossfeed.s1": "S1 · Improved 방식",
  "crossfeed.s2": "S2 · Default 방식",
  "crossfeed.s3": "S3 · ChuMoy 방식",
  "crossfeed.s4": "S4 · JanMeier 방식",
  inverted: "반전",
  "polarity.normal": "정상",
  vu: "VU 미터",
  fft: "스펙트럼",
  usb: "USB 오디오",
  optical: "광",
  coaxial: "동축",
  bluetooth: "블루투스",
  volume: "볼륨",
  sample_rate: "샘플레이트",
  auto: "자동",
  "4v": "4 V 출력",
  "5v": "5 V 출력",
  optical_1: "광 1",
  optical_2: "광 2",
  coaxial_1: "동축 1",
  coaxial_2: "동축 2",
  aes: "AES 입력",
  iis: "IIS 입력",
  static: "정적",
  dynamic: "동적",
  "45s": "45초",
  "40s": "40초",
  "50s": "50초",
  deg_0: "기본 (0°)",
  deg_90: "90° 회전",
  deg_180: "180° 회전",
  deg_270: "270° 회전",
  dac_volume: "DAC 볼륨 +/-",
  system_volume: "시스템 볼륨 +/-",
  prev_next_track: "이전·다음 곡",
  default: "기본",
  // UA6 theme names, which the official app's Korean screen leaves in English: written out in Hangul.
  far_peak: "파 피크",
  inked: "잉크드",
  shadow: "섀도",
  theme_1: "테마 1",
  theme_2: "테마 2",
  theme_3: "테마 3",
  theme_4: "테마 4",
  theme_5: "테마 5",
  theme_6: "테마 6",
  theme_7: "테마 7",
  theme_8: "테마 8",
  "15min": "15분",
  "1h": "1시간",
  "2h": "2시간",
  // TOPPING DX1 II (official app's Korean).
  analog: "아날로그",
  analog_lo_hp: "아날로그 (LO / HP)",
  digital_opt: "디지털 (OPT)",
  analog_digital: "아날로그 + 디지털",
  mode_1: "모드 1",
  mode_2: "모드 2",
  input: "입력 전환",
  "remote_lr_mode.prev_next_track": "이전 트랙 / 다음 트랙",
  mute: "음소거",
  adaptive: "미디어 제어 / 음소거 자동 전환",
  brightness: "밝기 전환",
  filter: "PCM 필터 전환",
  output: "출력 선택",
  eq: "로컬 PEQ 전환",
  gain: "게인 전환",
  scene: "씬 불러오기",
  display_mode: "상시 표시 전환",
  peq_route: "PEQ 출력 라우팅",
  volume_link: "볼륨 연동",
  control_target: "볼륨 조절 대상",
  display_off: "화면 끄기",
  play_pause: "재생 / 일시정지",
  previous_track: "이전 트랙",
  next_track: "다음 트랙",
  none: "기능 없음",
  // E50 II (official app's Korean).
  input_output: "입력 / 출력 전환",
  switch_filter: "필터 전환",
  switch_output_port: "출력 포트 전환",
  switch_peq_config: "PEQ 구성 전환",
  scene_c1: "씬 C1",
  scene_c2: "씬 C2",
  switch_scene: "씬 전환",
  switch_polarity: "극성 전환",
  switch_adat_channel: "ADAT 수신 채널 전환",
  preamp_adjustable: "프리앰프 모드(볼륨 조절 가능)",
  dac_fixed_0db: "DAC 모드(0 dB 고정)",
  "bluetooth_mode.on": "켜기",
  input_only: "블루투스 입력일 때만 켜기",
  "bluetooth_mode.off": { "Bluetooth Off": "블루투스 끄기", Off: "끄기" },
  disconnected: "연결 해제됨",
  connected: "연결됨",
  "bluetooth_connected.off": "꺼짐",
  single_click: "한 번 클릭",
  double_click: "두 번 클릭",
  clear_all: "모두 삭제",
  // DX9 Discrete (official app's Korean).
  manual: "수동",
  standard: "표준",
  swap: "교환",
  active_high: "High 레벨 활성",
  active_low: "Low 레벨 활성",
  all_outputs: "전체",
  line_all: { "All line outputs": "모든 라인 출력", "LINE ALL": "LINE ALL (라인 모두)" },
  pre_all: "모든 프리앰프 출력",
  hp_all: { "All headphone outputs": "모든 헤드폰 출력", "HP ALL": "HP ALL (헤드폰 모두)" },
  line_rca: "라인 RCA",
  line_xlr: "라인 XLR",
  pre_rca: "프리앰프 RCA",
  pre_xlr: "프리앰프 XLR",
  hp_635: "헤드폰 6.35",
  hp_44: "헤드폰 4.4",
  hp_xlr4: "헤드폰 XLR-4",
  preamp: "프리앰프",
  classic: "클래식",
  "vu_meter_style.blue": "파란색",
  all_on: { "All on": "모두 켬", "All On": "전체" },
  "level_meter.normal": { Normal: "보통", "Normal Page": "일반 페이지" },
  "screen_mode.normal": "보통",
  signal: "신호",
  follow_input: "입력 연동",
  follow_output: "출력 연동",
  input_select: "입력 선택",
  output_select: "출력 선택",
  gain_select: "게인",
  home_select: "홈 선택",
  brightness_select: "밝기",
  dim_screen: "화면 어둡게",
  trigger_toggle: "켜기/끄기 트리거",
  peq_config: "PEQ 설정",
  crossfeed_type: { "Crossfeed type": "크로스피드 유형", Crossfeed: "크로스피드", "Crossfeed Type": "크로스피드 유형" },
  crossfeed_config: "크로스피드 설정",
  // DX5 II (official app's Korean). Shared keys are merged into the entries above.
  hp_se: "HP SE (헤드폰 싱글엔드)",
  hp_bal: "HP BAL (헤드폰 밸런스)",
  line_se: "LINE SE (라인 싱글엔드)",
  line_bal: "LINE BAL (라인 밸런스)",
  "input_switch_mode.auto": "자동 감지",
  "screen_off_display.input_only": "입력만 표시",
  all_black: "완전히 끄기",
  "level_meter.fft": { "FFT Page": "FFT 페이지", FFT: "스펙트럼" },
  all_off: "모두 꺼짐",
  trigger_12v: "12V 트리거",
  follow_power: "전원 연동",
  follow_lineout: "라인 출력 연동",
  disabled: "비활성화됨",
  screen_off: "화면 어둡게",
  peq_select: "PEQ 선택",
  power_trigger: "켜기/끄기 트리거",
  pcm_filter: "PCM 필터",
  headphone_gain: "헤드폰 게인",
  peq_toggle: "PEQ 켜기/끄기",
  device_mute: "기기 음소거",
  input_adaptive: "입력에 따라 자동 조정",
  // D900 (official app's Korean). Shared keys are merged into the entries above.
  line_out: "라인 출력",
  usb_b: "USB-B 포트",
  usb_c: "USB-C 포트",
  swapped: "교체됨",
  high_level: "상위 레벨 액티브",
  low_level: "저수준 액티브",
  "i2s_dsd_mute.off": "사용 안 함",
  normal_page: "일반 페이지",
  fft_page: "FFT 페이지",
  no_memory: "없음",
  home: "홈 화면 전환",
  trigger: "전원 트리거",
  peq_on_off: "PEQ 켜기/끄기",
};

/** Actions by key (`ActionSpec.key`). */
const ACTIONS_KO: Readonly<Record<string, Label>> = {
  scene_recall: "씬 불러오기",
  scene_save: "씬 저장",
  // E50 II and DX5 II
  sel_press: "SEL 누르기",
  bt_pairing_clear: { "Bluetooth Pairing Records": "블루투스 페어링 기록", "Clear Pairing Records": "페어링 기록 지우기" },
};

/** Section titles by key, and section notes by the core's English. */
const SECTIONS_KO: Readonly<Record<string, string>> = {
  volume: "볼륨",
  input_settings: "입력 설정",
  output_settings: "출력 설정",
  display_settings: "디스플레이 설정",
  advanced_settings: "고급 설정",
  cycle_range: "전환 항목",
  scenes: "씬",
  microphone: "마이크",
  // E50 II
  sel_control: "SEL 터치 제어",
  bluetooth: "블루투스",
  optical_input: "광 입력",
  // DX5 II and D900
  input: "입력",
  output: "출력",
};

/**
 * Longer texts of the core by their English: section notes, confirmations and why a control is locked. The
 * official app's Korean where it has them.
 */
const TEXTS_KO: Readonly<Record<string, string>> = {
  "Keep at least one item in each cycle range. Output switching cycles only through the selections for the active mode.":
    "각 전환 항목에서 항목을 하나 이상 선택하세요. 출력 전환 기능을 사용하면 현재 모드에서 선택한 출력이 순서대로 전환됩니다.",
  "Save up to three presets for quick switching between different listening scenarios. Each preset stores the input, output, volume, and local EQ selection. Note: Cloud EQ settings are not stored.":
    "최대 3개의 프리셋을 저장하여 다양한 사용 환경에서 빠르게 전환할 수 있습니다. 각 프리셋에는 입력 채널, 출력 채널, 볼륨 및 로컬 EQ 선택이 저장됩니다. (단, 클라우드 EQ는 저장되지 않습니다.)",
  "Enable fixed 0 dB?": "고정 0 dB를 활성화할까요?",
  "Enabling this mode disables headphone output and fixes the line and OPT output volumes at 0 dB. Volume cannot be adjusted on this device. Lower the volume on downstream equipment before confirming.":
    "활성화하면 헤드폰 출력을 사용할 수 없으며 라인 및 OPT 출력 볼륨이 0 dB로 고정되어 이 기기에서 볼륨을 조절할 수 없습니다. 먼저 후단 기기의 볼륨을 낮춘 후 활성화를 확인하세요.",
  Enable: "활성화",
  "Disable fixed 0 dB?": "고정 0 dB를 비활성화할까요?",
  "Disabling this mode restores the output combination, volume levels, and volume linking state from before it was enabled, which may re-enable headphone output. The current mute state remains unchanged.":
    "비활성화하면 활성화 전의 출력 조합, 볼륨 및 볼륨 연동 상태가 복원되며 헤드폰 출력이 다시 활성화될 수 있습니다. 현재 음소거 상태는 유지됩니다.",
  Disable: "비활성화",
  "Save to {choice}": "{choice}에 저장",
  "The current device state will overwrite this scene. Mute state is not saved.": "현재 기기 상태로 이 씬을 덮어씁니다. 음소거 상태는 저장되지 않습니다.",
  "Fixed 0 dB is active. Recalling this scene will restore full-volume output immediately. Mute state is not saved.":
    "고정 0 dB가 활성화되어 있습니다. 이 씬을 불러오면 즉시 최대 볼륨으로 출력됩니다. 음소거 상태는 저장되지 않습니다.",
  Save: "저장",
  "the DX1 II has not said yet which commands it speaks": "DX1 II가 아직 명령 체계를 알려 주지 않았어요",
  "the DX1 II is still sending its state after connecting; wait a few seconds": "DX1 II가 연결 직후 상태를 보내는 중이에요. 몇 초 뒤에 바꿀 수 있어요",
  "the DX1 II's PEQ configs have not arrived yet": "DX1 II의 PEQ 설정을 아직 받지 못했어요",
  "the DX1 II keeps up to 3 PEQ configs and cannot delete one; overwrite one of them instead": "DX1 II는 PEQ 설정을 3개까지 두고 지울 수 없어요. 대신 그중 하나를 덮어쓰세요",
  "the DX1 II has not reported its PEQ config yet": "DX1 II가 아직 PEQ 설정을 알려 주지 않았어요",
  "this device does not create EQ presets": "이 장치는 EQ 프리셋을 만들지 않아요",
  "this DX1 II firmware uses the older command set, which has no scenes in dacctl": "이 DX1 II 펌웨어는 이전 명령 체계를 써서 dacctl에서는 씬을 쓸 수 없어요",
  "the DX1 II is in standby; power it on first": "DX1 II가 대기 중이에요. 먼저 전원을 켜 주세요",
  "Device is busy, controls are temporarily locked": "장치가 사용 중입니다. 제어가 일시적으로 잠겼습니다",
  "this DX1 II firmware uses the older command set, where dacctl changes only the input, PCM filter, headphone gain and PEQ":
    "이 DX1 II 펌웨어는 이전 명령 체계를 써서 dacctl은 입력, PCM 필터, 헤드폰 게인, PEQ만 바꿔요",
  "Gain cannot be changed while HP output is off": "HP 출력이 꺼져 있으면 게인을 변경할 수 없습니다",
  "the LO and OPT outputs are fixed at 0 dB; turn fixed 0 dB off to change the volume": "LO와 OPT 출력이 0 dB로 고정되어 있어요. 볼륨을 바꾸려면 고정 0 dB를 끄세요",
  "the volume control target is fixed while volume link or fixed 0 dB is on": "볼륨 연동이나 고정 0 dB가 켜져 있으면 볼륨 조절 대상을 바꿀 수 없어요",
  "Linking requires analog and OPT outputs with fixed 0 dB off":
    "볼륨 연동은 아날로그와 OPT 출력이 모두 활성화되고 고정 0 dB가 꺼진 경우에만 사용할 수 있습니다",
  "this DX1 II firmware's microphone is set through the official helper app": "이 DX1 II 펌웨어의 마이크는 공식 도우미 앱으로 설정해요",
  "the microphone is off on the OPT input": "OPT 입력에서는 마이크를 쓸 수 없어요",
  "the microphone is not ready; wait for the DX1 II to report it again": "마이크가 준비되지 않았어요. DX1 II가 다시 알려 줄 때까지 기다려 주세요",
  // E50 II, the official app's Korean where it has them.
  "Single-click or double-click SEL to run the action assigned to it": "SEL을 한 번 또는 두 번 클릭해 지정된 기능을 실행합니다",
  "Configure Bluetooth availability, codec, and pairing records.": "블루투스 연결 방식, 코덱 및 페어링 기록을 설정합니다.",
  "The device detects S/PDIF or ADAT automatically. The channel settings apply to ADAT only.":
    "S/PDIF 또는 ADAT를 자동 감지합니다. 채널 설정은 ADAT에만 적용됩니다.",
  "Keep at least one item in each cycle range": "각 전환 항목에서 항목을 하나 이상 선택하세요",
  "Clear Bluetooth pairing records?": "블루투스 페어링 기록을 지울까요?",
  "This removes all pairing records and disconnects Bluetooth. Connection mode and codec settings remain unchanged.":
    "모든 페어링 기록을 삭제하고 블루투스 연결을 해제합니다. 연결 모드와 코덱 설정은 유지됩니다.",
  "Clear All": "모두 삭제",
  "The current main device settings will be saved. Mute, Bluetooth pairing records, and remote control and SEL button functions will not be saved. PEQ saves only the local OFF/EQ1/EQ2/EQ3 selection.":
    "현재 주요 기기 설정을 저장합니다. 음소거, 블루투스 페어링 기록, 리모컨 및 SEL 버튼 기능은 저장되지 않습니다. PEQ는 로컬 OFF/EQ1/EQ2/EQ3 선택만 저장합니다.",
  "Switch the USB audio mode?": "USB 오디오 모드를 바꿀까요?",
  "The E50 II restarts its USB connection in the new mode, so playback stops. dacctl waits up to 45 s for it to come back and reads it again.":
    "E50 II가 새 모드로 USB 연결을 다시 시작해서 재생이 멈춰요. dacctl은 장치가 돌아올 때까지 최대 45초 기다렸다가 다시 읽어요.",
  Switch: "바꾸기",
  "Switch to DAC mode (fixed 0 dB)?": "DAC 모드(0 dB 고정)로 바꿀까요?",
  "The outputs play at a fixed 0 dB, full level, and the volume is locked. Lower the volume on the connected amplifier or speakers first.":
    "출력이 0 dB(최대 레벨)로 고정되고 볼륨을 조절할 수 없어요. 먼저 연결된 앰프나 스피커의 볼륨을 낮추세요.",
  "Turn on an output at 0 dB?": "0 dB 출력을 켤까요?",
  "DAC mode fixes the outputs at 0 dB, full level: the output you turn on plays at full level at once. Lower the volume on the equipment connected to it first.":
    "DAC 모드에서는 출력이 0 dB(최대 레벨)로 고정되어, 켜는 출력이 바로 최대 레벨로 나와요. 먼저 그 출력에 연결된 기기의 볼륨을 낮추세요.",
  "Turn On": "켜기",
  "Syncing device state...": "장치 상태 동기화 중...",
  "Failed to read device config. Click refresh and try again.": "장치 설정을 읽지 못했습니다. [새로 고침]을 클릭하여 다시 시도해 주세요.",
  "This firmware version does not support device controls. Update to V1.52 or later, then reconnect the device.":
    "현재 펌웨어 버전은 장치 제어를 지원하지 않습니다. V1.52 이상으로 업데이트한 후 장치를 다시 연결하세요.",
  "Exit the device system settings before making changes": "기기 시스템 설정을 종료한 후 변경하세요",
  "Wake the device before changing settings": "기기가 대기 모드 상태입니다. 먼저 기기를 켜고(전원을 켜고) 다시 시도해 주세요.",
  "DAC mode is fixed at 0 dB. Volume is locked, but mute remains available.":
    "DAC 모드는 0 dB로 고정됩니다. 볼륨은 조절할 수 없지만 음소거는 사용할 수 있습니다.",
  "High output level is fixed to DSD F-1; switch to Low to choose a filter":
    "높은 출력 레벨에서는 DSD F-1로 고정됩니다. 필터를 선택하려면 낮은 출력 레벨로 전환하세요",
  "Bluetooth is off; turn it on to change aptX Adaptive": "블루투스가 꺼져 있어요. aptX Adaptive를 바꾸려면 먼저 켜세요",
  "Local configs have reached the device limit (max 3). Overwrite an existing config instead.":
    "로컬 설정이 장치 한도에 도달했습니다(최대 3). 기존 설정을 덮어쓰세요.",
  "the E50 II's PEQ configs have not arrived yet": "E50 II의 PEQ 설정을 아직 받지 못했어요",
  // DX9 Discrete (official app's Korean where it has the words).
  "Reading the device communication capabilities. No control commands will be sent until this check finishes.":
    "장치 통신 기능을 확인하고 있습니다. 확인이 끝날 때까지 제어 명령을 보내지 않습니다.",
  "Loading...": "불러오는 중...",
  "The volume is fixed: the conversion mode is DAC and a line output is selected": "변환 모드가 DAC이고 라인 출력을 골라서 볼륨이 고정되어 있어요",
  "Turn Bluetooth mode on first": "먼저 블루투스 모드를 켜 주세요",
  "Turn Remote on first": "먼저 원격을 켜 주세요",
  "the DX9 Discrete's PEQ configs have not arrived yet": "DX9 Discrete의 PEQ 설정을 아직 받지 못했어요",
  "the DX9 Discrete keeps up to 10 PEQ configs": "DX9 Discrete는 PEQ 설정을 10개까지 둬요",
  "the DX9 Discrete is still sending its PEQ configs": "DX9 Discrete가 아직 PEQ 설정을 보내는 중이에요",
  "Current device settings will be saved to the selected scene. Power and mute state are not saved.":
    "현재 장치 설정이 선택한 장면에 저장됩니다. 전원 및 음소거 상태는 저장되지 않습니다.",
  UAC: "UAC 모드",
  "Switching to {choice} will re-enumerate USB and interrupt playback. You may need to select the computer's playback device again and resume playback afterward. Switch now?":
    "{choice}(으)로 전환하면 USB가 다시 열거되고 재생이 중단됩니다. 완료 후 컴퓨터의 재생 장치를 다시 선택하고 재생을 재개해야 할 수 있습니다. 전환하시겠습니까?",
  "Conversion mode: DAC": "변환 모드: DAC",
  "In DAC mode the line outputs play at full level and the volume no longer controls them. Lower the volume of the equipment after the DX9 Discrete before confirming.":
    "DAC 모드에서는 라인 출력이 최대 레벨로 나오고 볼륨으로 조절할 수 없어요. 확인하기 전에 DX9 Discrete 뒤에 연결한 기기의 볼륨을 낮추세요.",
  "{choice} at full level": "{choice}: 최대 레벨 출력",
  "The conversion mode is DAC, so this output plays at full level and the volume does not control it. Lower the volume of the equipment after the DX9 Discrete before confirming.":
    "변환 모드가 DAC라서 이 출력은 최대 레벨로 나오고 볼륨으로 조절할 수 없어요. 확인하기 전에 DX9 Discrete 뒤에 연결한 기기의 볼륨을 낮추세요.",
  "Power Trigger: {choice}": "전원 트리거: {choice}",
  "The 12 V trigger turns the equipment connected to it on and off. Check what is connected before changing it.":
    "12V 트리거는 거기에 연결한 기기의 전원을 켜고 꺼요. 바꾸기 전에 무엇이 연결되어 있는지 확인하세요.",
  Change: "변경",
  // DX5 II: the official app's Korean where it has the text. The UAC question is adapted from the official D10 III's;
  // the other warnings, but clearing the pairing records, are dacctl's safety additions.
  "Keep at least one cycle item in each group. Firmware always keeps OFF for PEQ and crossfeed.":
    "각 그룹에 최소 한 항목을 유지하세요. PEQ와 크로스피드의 OFF는 펌웨어가 항상 유지합니다.",
  "Switch to UAC {choice}?": "UAC {choice}(으)로 전환할까요?",
  "Switching to UAC {choice} will re-enumerate USB and interrupt playback. You may need to select the computer’s playback device again and resume playback afterward.":
    "UAC {choice}(으)로 전환하면 USB가 다시 열거되고 재생이 중단됩니다. 완료 후 컴퓨터의 재생 장치를 다시 선택하고 재생을 재개해야 할 수 있습니다.",
  "Set the line mode to DAC?": "라인 모드를 DAC로 바꿀까요?",
  "Warning: in DAC mode the LINE outputs (LINE ALL, LINE SE, LINE BAL) play at full level, and the DX5 II's volume no longer controls them. Turn down the amplifier or powered speakers on those outputs first.":
    "주의: DAC 모드에서는 LINE 출력(LINE ALL, LINE SE, LINE BAL)이 최대 레벨로 나오고 DX5 II의 볼륨으로 조절할 수 없어요. 먼저 그 출력에 연결한 앰프나 액티브 스피커의 볼륨을 낮춰 주세요.",
  "Set to DAC": "DAC로 바꾸기",
  "Select {choice}?": "{choice}을(를) 고를까요?",
  "Warning: the line mode is DAC, so this LINE output plays at full level, and the DX5 II's volume does not control it. Turn down the amplifier or powered speakers on it first.":
    "주의: 라인 모드가 DAC라서 이 LINE 출력은 최대 레벨로 나오고 DX5 II의 볼륨으로 조절할 수 없어요. 먼저 그 출력에 연결한 앰프나 액티브 스피커의 볼륨을 낮춰 주세요.",
  Select: "고르기",
  "Change the power trigger to {choice}?": "전원 트리거를 {choice}(으)로 바꿀까요?",
  "Warning: this changes what switches the DX5 II on and off (an audio signal, a 12 V trigger input, or neither). Equipment switched together with it may turn on or off.":
    "주의: DX5 II를 켜고 끄는 방식(오디오 신호, 12V 트리거 입력, 둘 다 아님)이 바뀌어요. 함께 켜지고 꺼지는 기기가 켜지거나 꺼질 수 있어요.",
  "Change the 12V trigger output to {choice}?": "12V 트리거 출력을 {choice}(으)로 바꿀까요?",
  "Warning: equipment wired to the 12V trigger output, such as a power amplifier, switches on and off with this setting. Check that this is safe for it.":
    "주의: 12V 트리거 출력에 연결한 기기(파워 앰프 등)가 이 설정에 따라 켜지고 꺼져요. 그 기기에 안전한지 확인해 주세요.",
  "Change the DC detection sensitivity to {choice}?": "DC 감지 감도를 {choice}(으)로 바꿀까요?",
  "Warning: DC detection protects the headphones and speakers on the DX5 II's outputs. At low sensitivity it reacts later to DC on an output.":
    "주의: DC 감지는 DX5 II의 출력에 연결한 헤드폰과 스피커를 보호해요. 감도가 낮으면 출력의 DC에 늦게 반응해요.",
  "Paired devices will be removed and must be paired again.": "페어링된 기기가 제거되며 다시 페어링해야 합니다.",
  Confirm: "확인",
  "Overwrite scene {choice}?": "씬 {choice}을(를) 덮어쓸까요?",
  "Warning: the scene stored on the DX5 II is replaced with the current state. This cannot be undone.":
    "주의: DX5 II에 저장된 씬이 지금 상태로 바뀌어요. 되돌릴 수 없어요.",
  Overwrite: "덮어쓰기",
  "Checking the DX5 II firmware": "DX5 II 펌웨어 확인 중",
  "Update the firmware to use device controls": "펌웨어 업데이트 후 장치 제어를 사용할 수 있습니다",
  "Reading DX5 II device parameters...": "DX5 II 장치 매개변수를 불러오는 중...",
  "Waking device": "기기를 깨우는 중",
  "this setting needs DX5 II firmware V2.40 or later": "이 설정은 DX5 II 펌웨어 V2.40 이상에서 쓸 수 있어요",
  "this setting needs DX5 II firmware V2.43 or later": "이 설정은 DX5 II 펌웨어 V2.43 이상에서 쓸 수 있어요",
  "Line out volume is fixed in LO-D mode": "LO-D 모드에서는 라인 출력 볼륨이 최대 출력으로 고정됩니다.",
  "High gain is unavailable for line out": "라인 출력에서는 하이 게인을 사용할 수 없습니다.",
  "Crossfeed is unavailable in UAC1.0 mode": "UAC1.0 모드에서는 Crossfeed 기능을 사용할 수 없습니다",
  "the manual cycle range is used when the switching mode is Manual": "수동 전환 범위는 전환 방식이 수동일 때 써요",
  "Clear command sent. Please wait.": "지우기 명령을 전송했습니다. 잠시만 기다려 주세요.",
  "the DX5 II's PEQ configs have not arrived yet": "DX5 II의 PEQ 설정을 아직 받지 못했어요",
  "the DX5 II keeps up to 10 PEQ configs": "DX5 II는 PEQ 설정을 10개까지 둬요",
  "a new PEQ config is on its way": "새 PEQ 설정을 만드는 중이에요",
  "the DX5 II reported this cycle range without OFF; set it on the device": "DX5 II가 이 전환 범위를 OFF 없이 알려 왔어요. 장치에서 설정해 주세요",
  // D900: dacctl's safety questions, and the official app's words where it has them. Texts the models above share
  // (Switch, Change, the DAC mode and UAC1.0 crossfeed notices) are theirs.
  "Switch to Line Out?": "라인 출력으로 바꿀까요?",
  "DAC mode is fixed at 0 dB. Volume is locked, but mute remains available. Lower the volume on downstream equipment first.":
    "DAC 모드는 0 dB로 고정됩니다. 볼륨은 조절할 수 없지만 음소거는 사용할 수 있습니다. 먼저 후단 기기의 볼륨을 낮추세요.",
  "Switch to {choice}?": "{choice}(으)로 바꿀까요?",
  "The D900 restarts its USB connection to change the USB audio mode: playback stops for a moment, and dacctl waits up to 60 s for it to come back. Crossfeed is unavailable in UAC1.0 mode.":
    "USB 오디오 모드를 바꾸려고 D900이 USB 연결을 다시 시작해요. 재생이 잠시 멈추고, dacctl은 최대 60초 동안 다시 연결되기를 기다려요. UAC1.0 모드에서는 Crossfeed 기능을 사용할 수 없습니다.",
  "Switch USB selection to {choice}?": "USB 선택을 {choice}(으)로 바꿀까요?",
  "The D900 may restart its USB connection: playback stops for a moment, and dacctl waits up to 60 s for it to come back.":
    "D900이 USB 연결을 다시 시작할 수 있어요. 재생이 잠시 멈추고, dacctl은 최대 60초 동안 다시 연결되기를 기다려요.",
  "Use only {choice}?": "{choice}만 쓸까요?",
  "The D900 then turns its other USB port off. dacctl cannot tell which port this PC is connected to: if it is the other one, the D900 drops off and dacctl loses it until you set USB selection back on the D900 itself.":
    "그러면 D900이 다른 USB 포트를 꺼요. dacctl은 이 PC가 어느 포트에 연결되어 있는지 알 수 없어요. 다른 포트라면 D900이 연결에서 빠지고, D900 본체에서 USB 선택을 되돌릴 때까지 dacctl이 장치를 잃어요.",
  "Change the power trigger?": "전원 트리거를 바꿀까요?",
  "The power trigger switches equipment connected to the D900's 12V trigger output on and off. Changing it may turn that equipment on or off now.":
    "전원 트리거는 D900의 12V 트리거 출력에 연결된 기기를 켜고 꺼요. 바꾸면 그 기기가 지금 켜지거나 꺼질 수 있어요.",
  "Current D900 settings will be saved to the selected scene. Power and mute states are not saved.":
    "현재 D900 설정을 선택한 장면에 저장합니다. 전원 및 음소거 상태는 저장되지 않습니다.",
  "the D900 is in standby; power it on first": "D900이 대기 중이에요. 먼저 전원을 켜 주세요",
  "the D900 is not ready yet": "D900이 아직 준비되지 않았어요",
  "the D900's firmware does not support web control; update it to V1.52 or later first": "D900 펌웨어가 웹 제어를 지원하지 않아요. 먼저 V1.52 이상으로 업데이트해 주세요",
  "Cannot manually select input source in auto-detect mode, please switch to manual selection mode first":
    "자동 감지 모드에서 입력 소스를 수동으로 선택할 수 없습니다. 먼저 수동 선택 모드로 전환하십시오.",
  "the D900's PEQ configs have not arrived yet": "D900의 PEQ 설정을 아직 받지 못했어요",
  "the D900 keeps up to 10 PEQ configs": "D900은 PEQ 설정을 10개까지 둬요",
  "the D900 is still sending its PEQ configs": "D900이 아직 PEQ 설정을 보내는 중이에요",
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
  "Writes codec registers": {
    summary: "코덱 레지스터 직접 쓰기",
    reason: "공식 앱이 I2C로 코덱 레지스터와 USB 칩 EEPROM에 값을 직접 써요. DACctl은 레지스터 명령을 보내지 않아요.",
    from: "Its official app writes raw codec registers and USB-chip EEPROM over I2C. DACctl sends no register commands.",
  },
  "Gaming EQ unsupported": {
    summary: "게이밍 EQ 미지원",
    reason: "게임·시네마 프리셋과 효과가 있는 게이밍 EQ라서 DACctl이 아직 다룰 수 없어요.",
    from: "A gaming EQ with game and cinema presets and effects that DACctl can't represent yet.",
  },
  "Needs JCally's server": {
    summary: "JCally 서버 필요",
    reason: "USB ID, 기능, EQ 범위가 JCally 온라인 서비스에만 있어요. DACctl은 그 서비스를 쓰지 않아요.",
    from: "Its USB ids, features and EQ limits exist only in JCally's online service, which DACctl doesn't use.",
  },
  "Needs WalkPlay's server": {
    summary: "WalkPlay 서버 필요",
    reason: "공식 앱이 USB ID, 기능, EQ 범위를 WalkPlay 온라인 서비스에서 받아 와요. DACctl은 그 서비스를 쓰지 않아요.",
    from: "Its official app gets its USB ids, features and EQ limits from WalkPlay's online service, which DACctl doesn't use.",
  },
  "Vendor requests, not HID": {
    summary: "HID가 아닌 벤더 요청",
    reason: "공식 앱이 HID 리포트가 아니라 USB 벤더 요청으로 제어해요. DACctl 웹앱은 WebHID만 써요.",
    from: "Its official app controls it with USB vendor requests, not HID reports. DACctl's web app speaks WebHID only.",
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
    pattern: /^This DX5 II runs firmware V(.+); its official app controls it from V2\.37 on, so dacctl leaves it alone\. Update the firmware first\.$/,
    ko: (version) => `이 DX5 II의 펌웨어는 V${version}이에요. 공식 앱은 V2.37부터 제어하므로 dacctl은 장치를 건드리지 않아요. 먼저 펌웨어를 업데이트해 주세요.`,
  },
  {
    pattern: /^The DX5 II's PEQ config EQ(\d+) did not arrive in full\. Re-read to try again\.$/,
    ko: (n) => `DX5 II의 PEQ 설정 EQ${n}을 다 받지 못했어요. 다시 읽어 보세요.`,
  },
  {
    pattern:
      /^The DX5 II's PEQ config EQ(\d+) has separate left and right channels or fewer than 11 bands, so dacctl only shows its name\. Edit it in the official app\.$/,
    ko: (n) => `DX5 II의 PEQ 설정 EQ${n}은 왼쪽·오른쪽 채널이 따로이거나 밴드가 11개보다 적어서 dacctl은 이름만 보여 줘요. 공식 앱에서 편집해 주세요.`,
  },
  {
    pattern: /^This E50 II runs firmware V(.+); its official app controls it from V1\.52 on, so dacctl leaves it alone\. Update the firmware first\.$/,
    ko: (version) => `이 E50 II의 펌웨어는 V${version}이에요. 공식 앱은 V1.52부터 제어하므로 dacctl은 장치를 건드리지 않아요. 먼저 펌웨어를 업데이트해 주세요.`,
  },
  {
    pattern: /^The E50 II's settings did not read as its official app expects, so dacctl leaves it alone\. Please report this\.$/,
    ko: () => "E50 II의 설정이 공식 앱이 예상하는 형식으로 읽히지 않아서 dacctl은 장치를 건드리지 않아요. 이 내용을 보고해 주세요.",
  },
  {
    pattern: /^The E50 II's PEQ config EQ(\d+) did not arrive in full\. Re-read to try again\.$/,
    ko: (n) => `E50 II의 PEQ 설정 EQ${n}을 다 받지 못했어요. 다시 읽어 보세요.`,
  },
  {
    pattern: /^The E50 II's PEQ config EQ(\d+) has separate left and right channels, so dacctl only shows its name\. Edit it in the official app\.$/,
    ko: (n) => `E50 II의 PEQ 설정 EQ${n}은 왼쪽·오른쪽 채널이 따로라서 dacctl은 이름만 보여 줘요. 공식 앱에서 편집해 주세요.`,
  },
  // E50 II
  {
    pattern: /^The E50 II did not send its settings and status as its official app expects, so dacctl changes nothing\. Re-read to try again\.$/,
    ko: () => "E50 II가 공식 앱이 기다리는 설정과 상태를 보내지 않아서 dacctl은 아무것도 바꾸지 않아요. 다시 읽어 보세요.",
  },
  {
    pattern:
      /^The E50 II is playing a PEQ preview from its official app, so what you hear may differ from the PEQ config dacctl shows\. End the preview in the official app\.$/,
    ko: () =>
      "E50 II가 공식 앱의 PEQ 미리 듣기를 재생하고 있어서 들리는 소리가 dacctl이 보여 주는 PEQ 설정과 다를 수 있어요. 공식 앱에서 미리 듣기를 끝내 주세요.",
  },
  {
    pattern:
      /^This D900's firmware does not support the control protocol its official app needs \(V1\.52 or later\), so dacctl leaves it alone\. Update the firmware first\.$/,
    ko: () => "이 D900의 펌웨어는 공식 앱에 필요한 제어 프로토콜(V1.52 이상)을 지원하지 않아서 dacctl은 장치를 건드리지 않아요. 먼저 펌웨어를 업데이트해 주세요.",
  },
  {
    pattern: /^The D900 sent a settings block dacctl does not understand, so it changes nothing\. Re-read to try again\.$/,
    ko: () => "D900이 dacctl이 알 수 없는 설정 값을 보내서 아무것도 바꾸지 않아요. 다시 읽어 보세요.",
  },
  {
    pattern: /^The D900 refused a change \(command (0x[0-9A-F]{4}), status (\d+)\) and keeps its current value\.$/,
    ko: (command, status) => `D900이 변경을 거절해서(명령 ${command}, 상태 ${status}) 지금 값을 그대로 둬요.`,
  },
  {
    pattern: /^The D900 could not send its PEQ configs \(status (\d+)\)\. Re-read to try again\.$/,
    ko: (status) => `D900이 PEQ 설정을 보내지 못했어요(상태 ${status}). 다시 읽어 보세요.`,
  },
  {
    pattern: /^The D900's PEQ configs did not arrive consistently\. Re-read to try again\.$/,
    ko: () => "D900의 PEQ 설정이 앞뒤가 맞지 않게 왔어요. 다시 읽어 보세요.",
  },
  {
    pattern: /^The D900's PEQ config EQ(\d+) did not arrive in full\. Re-read to try again\.$/,
    ko: (n) => `D900의 PEQ 설정 EQ${n}을 다 받지 못했어요. 다시 읽어 보세요.`,
  },
  {
    pattern: /^The D900's PEQ config EQ(\d+) has separate left and right channels, so dacctl only shows its name\. Edit it in the official app\.$/,
    ko: (n) => `D900의 PEQ 설정 EQ${n}은 왼쪽·오른쪽 채널이 따로라서 dacctl은 이름만 보여 줘요. 공식 앱에서 편집해 주세요.`,
  },
  {
    pattern: /^The DX9 Discrete sent settings dacctl does not recognise, so it changes nothing\. Its official app needs firmware V0\.46 or later\.$/,
    ko: () => "DX9 Discrete가 dacctl이 알아볼 수 없는 설정을 보내서 아무것도 바꾸지 않아요. 공식 앱은 펌웨어 V0.46 이상이 필요해요.",
  },
  {
    pattern:
      /^This DX1 II reports the older command set \(or no command set\), so dacctl changes only its input, PCM filter, headphone gain and PEQ\. Update the firmware to change the rest\.$/,
    ko: () => "이 DX1 II는 이전 명령 체계를 쓰거나 체계를 알려 주지 않아서 dacctl은 입력, PCM 필터, 헤드폰 게인, PEQ만 바꿔요. 나머지를 바꾸려면 펌웨어를 업데이트해 주세요.",
  },
  {
    pattern: /^The DX1 II's PEQ config EQ(\d+) did not arrive in full\. Re-read to try again\.$/,
    ko: (n) => `DX1 II의 PEQ 설정 EQ${n}을 다 받지 못했어요. 다시 읽어 보세요.`,
  },
  {
    pattern:
      /^The DX1 II's PEQ config EQ(\d+) has separate left and right channels or uses an 11th band, so dacctl only shows its number\. Edit it in the official app\.$/,
    ko: (n) => `DX1 II의 PEQ 설정 EQ${n}은 왼쪽·오른쪽 채널이 따로이거나 11번째 밴드를 써서 dacctl은 번호만 보여 줘요. 공식 앱에서 편집해 주세요.`,
  },
  {
    pattern: /^The device reports filter type (\d+) on EQ band (\d+), which dacctl does not know, so it leaves the EQ alone\. Please report this\.$/,
    ko: (type, band) =>
      `장치가 EQ 밴드 ${band}의 필터 종류를 dacctl이 모르는 값 ${type}(으)로 알려 와서 EQ를 건드리지 않아요. 이 내용을 보고해 주세요.`,
  },
  {
    pattern: /^The (.+)'s firmware (.+) is older than (.+)\. The official app asks to update it with the MOONDROP app before it changes the EQ, so dacctl leaves the EQ alone\.$/,
    ko: (model, version, min) =>
      `${model}의 펌웨어 버전(${version})이 ${min}보다 낮아요. 공식 앱은 EQ를 바꾸기 전에 MOONDROP 앱으로 업데이트하라고 안내해서 dacctl도 EQ를 건드리지 않아요.`,
  },
  {
    pattern: /^The (.+)'s firmware version could not be read as numbers, so dacctl cannot tell whether it is (.+) or later and leaves the EQ alone\. Please report this\.$/,
    ko: (model, min) => `${model}의 펌웨어 버전을 숫자로 읽지 못해 ${min} 이상인지 알 수 없어서 dacctl은 EQ를 건드리지 않아요. 이 내용을 보고해 주세요.`,
  },
  {
    pattern: /^The (.+) headset is not connected to its receiver\. Turn it on, wait until it connects, then re-read the settings\.$/,
    ko: (model) => `${model} 헤드셋이 수신기에 연결되어 있지 않아요. 헤드셋을 켜고 연결될 때까지 기다린 뒤 설정을 다시 읽어 주세요.`,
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
  {
    pattern: /^The device reports firmware version FF\.FF\.FF, which means it is waiting for a firmware update, so dacctl sends it nothing more\. Update or restore it with the official app first\.$/,
    ko: () => "장치가 펌웨어 버전을 FF.FF.FF로 알려 왔어요. 펌웨어 업데이트를 기다리는 상태라서 dacctl은 더 아무것도 보내지 않아요. 먼저 공식 앱으로 업데이트하거나 복구해 주세요.",
  },
  {
    pattern: /^The device does not report the EH50's digital filters \(minimum or linear phase, fast or slow\), so dacctl leaves the digital filter alone\. Please report this\.$/,
    ko: () => "장치가 EH50의 디지털 필터(최소 위상·선형 위상, 빠름·느림)를 알려 오지 않아서 dacctl은 디지털 필터를 건드리지 않아요. 이 내용을 보고해 주세요.",
  },  // DX9 Discrete
  {
    pattern:
      /^The DX9 Discrete's PEQ config EQ(\d+) has separate left and right channels or a band dacctl cannot show, so dacctl only shows its name\. Edit it in the official app\.$/,
    ko: (n) => `DX9 Discrete의 PEQ 설정 EQ${n}은 왼쪽·오른쪽 채널이 따로이거나 dacctl이 보여 줄 수 없는 밴드가 있어서 이름만 보여 줘요. 공식 앱에서 편집해 주세요.`,
  },
  {
    pattern: /^The DX9 Discrete's PEQ config EQ(\d+) uses an 11th band\. dacctl, like the official editor, shows the first 10 and keeps the 11th as it is\.$/,
    ko: (n) => `DX9 Discrete의 PEQ 설정 EQ${n}은 11번째 밴드를 써요. dacctl은 공식 편집기처럼 앞의 10개만 보여 주고 11번째는 그대로 둬요.`,
  },
  {
    pattern: /^The DX9 Discrete did not report the new PEQ config (.+), so dacctl did not select it\. Re-read to check\.$/,
    ko: (name) => `DX9 Discrete가 새 PEQ 설정 ${name}을(를) 알려 오지 않아서 dacctl은 그 설정을 고르지 않았어요. 다시 읽어 확인해 보세요.`,
  },
  // D900
  {
    pattern: /^The D900 did not apply a change \(command (0x[0-9A-F]{4})\) and keeps its current value\.$/,
    ko: (command) => `D900이 변경을 적용하지 않아서(명령 ${command}) 지금 값을 그대로 둬요.`,
  },
  {
    pattern: /^The D900 did not answer as its official app expects, so dacctl changes nothing\. Re-read to try again\.$/,
    ko: () => "D900이 공식 앱이 예상하는 대로 답하지 않아서 아무것도 바꾸지 않아요. 다시 읽어 보세요.",
  },
  {
    pattern: /^The D900 did not send its PEQ configs\. Re-read to try again\.$/,
    ko: () => "D900이 PEQ 설정을 보내지 않았어요. 다시 읽어 보세요.",
  },
  {
    pattern: /^The D900 did not keep the new PEQ config\. Re-read to try again\.$/,
    ko: () => "D900에 새 PEQ 설정이 남지 않았어요. 다시 읽어 보세요.",
  },
  {
    pattern: /^The D900 did not keep the new name of EQ(\d+)\. Re-read to try again\.$/,
    ko: (n) => `D900에 EQ${n}의 새 이름이 남지 않았어요. 다시 읽어 보세요.`,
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
  if (NAMED_CHOICES.has(settingKey) || NAMED_CHOICE_KEYS.has(choice.key)) return choice.label;
  return lookup(CHOICES_KO[`${settingKey}.${choice.key}`] ?? CHOICES_KO[choice.key], choice.label);
}

/** An unsupported model's summary and reason in Korean, or `undefined` if they have none (or an outdated one). */
export function koreanUnsupported(model: Pick<UnsupportedModelInfo, "summary" | "reason">): { summary: string; reason: string } | undefined {
  const found = UNSUPPORTED_KO[model.summary];
  return found && found.from === model.reason ? { summary: found.summary, reason: found.reason } : undefined;
}

/** An action's label in Korean, or `undefined` if it has none. */
export function koreanActionLabel(spec: Pick<ActionSpec, "key" | "label">): string | undefined {
  return lookup(ACTIONS_KO[spec.key], spec.label);
}

/** An action's label in the page's language. */
export function actionLabel(spec: Pick<ActionSpec, "key" | "label">, language: Lang = lang): string {
  return (language === "ko" && koreanActionLabel(spec)) || spec.label;
}

/** A section's title in the page's language. */
export function sectionLabel(section: Pick<Section, "key" | "label">, language: Lang = lang): string {
  return (language === "ko" && SECTIONS_KO[section.key]) || section.label;
}

/** A longer text of the core (a section note, a confirmation, a lock reason) in the page's language. */
export function coreText(text: string, language: Lang = lang): string {
  return (language === "ko" && TEXTS_KO[text]) || text;
}

/** Whether a longer text of the core has Korean. */
export function hasKoreanText(text: string): boolean {
  return TEXTS_KO[text] !== undefined;
}

/** A confirmation in the page's language, with `{choice}` filled in. */
export function confirmText(confirm: Confirm, choice = "", language: Lang = lang): Confirm {
  const fill = (text: string) => coreText(text, language).replaceAll("{choice}", choice);
  return { title: fill(confirm.title), body: fill(confirm.body), button: fill(confirm.button) };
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
