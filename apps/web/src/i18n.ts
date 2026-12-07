import { escapeHtml, Html } from "./html.ts";
import type { Lang } from "./prefs.ts";

/**
 * The web app's words in English and Korean, and the page's language.
 *
 * The language is read once, at startup, from `<html lang>`: the address's language (Korean under /ko/,
 * routes.ts), which the pre-rendered page carries and the inline script in index.html sets before the first
 * paint. Switching loads the page's address in the other language (shell.ts), so nothing here changes while
 * the page runs. The views rendered for any language take it as an argument (`translate`, view.ts).
 * Outside a page (the tests) it is English.
 *
 * Messages may hold `{name}` placeholders, filled from `params`. A message that depends on a count has
 * plural forms, chosen by `params.count` with the language's plural rules (Korean needs only one form).
 *
 * Stays in English in both languages: model and brand names, the status names Verified, Unverified and
 * Unsupported, the Protocol log's contents and the GitHub report form. The core's own words (setting and
 * choice labels, the reasons of unsupported models) are translated in core-text.ts.
 */

export type { Lang };

/** One message, or its plural forms. */
export type Message = string | { readonly one: string; readonly other: string };

type Params = Readonly<Record<string, string | number>>;

const en = {
  // App shell and index.html
  "shell.home": "DACctl home",
  "shell.devices": "Devices",
  "shell.collapse": "Collapse sidebar",
  "shell.expand": "Expand sidebar",
  "shell.toDark": "Switch to dark mode",
  "shell.toLight": "Switch to light mode",
  "shell.langUnapplied":
    "Your EQ edits haven't been applied to the device. Switching the language reloads the page, so they will be lost. Switch anyway?",
  "connect.device": "Connect device",
  "log.title": "Protocol log",
  "log.copy": "Copy",
  "log.clear": "Clear",

  // Status names: the same words in every language (docs/protocols/README.md).
  "status.verified": "Verified",
  "status.unverified": "Unverified",
  "status.unsupported": "Unsupported",

  // The open device
  "device.firmware": "Firmware {version}",
  "device.connected": "Connected",
  "device.simulated": "Simulated",
  "device.reading": "Reading…",
  "device.reconnecting": "Reconnecting…",
  "device.notConnected": "Not connected",
  "callout.title": "Unverified model",
  "callout.body": "This model hasn't been tested on a real device yet. If you try it, please report what works and what doesn't.",
  "callout.report": "Report on GitHub",
  "callout.howto": "Open {log} at the bottom of the page, press {copy} and paste it into the report.",

  // Notices
  "notice.setFailed": "Could not change this setting: {error}",
  "notice.unanswered":
    "{count} of the device's status queries got no reply. Settings that depend on them stay disabled. Reconnecting the device may help.",
  "notice.lost": "Lost the device while reading its settings: {error}",
  // A change after which the device drops off USB and comes back (a TOPPING DX1 II waking from standby).
  "notice.reconnecting": "{name} restarts its USB connection after this change. Reconnecting…",
  "notice.reconnectFailed": "{name} did not come back within {seconds} s. Connect it again.",
  "notice.openFailed": "Could not open {name}: {error}. Another tab or app (such as the vendor's web app) may be using it.",
  "notice.openFailedUnnamed": "Could not open the device: {error}. Another tab or app (such as the vendor's web app) may be using it.",
  "notice.pickerFailed": "Could not open the device picker: {error}",
  "notice.connectFailed": "Could not connect: {error}.",
  // The picker returned no device too soon to have been shown (connect-text.ts).
  "notice.noPicker":
    "The browser did not open its device picker. Access to HID devices may be blocked in this site's settings (HID devices) or by a browser policy.",
  "notice.noPickerAndroid": "The browser on this phone did not open its device picker.",
  // After an attempt on Android that opened no device (connect-text.ts). The versions are the phone's.
  "notice.androidHint": "On Android, WebHID needs Chrome 158 or later on Android 17 or later, and may not work on every phone yet.",
  "notice.androidHintVersions":
    "On Android, WebHID needs Chrome 158 or later on Android 17 or later, and may not work on every phone yet (this phone: {versions}).",
  "notice.deviceIds": "{name} (VID {vid}, PID {pid})",
  "notice.unnamedDevice": "This device",
  "notice.unsupported": "{device} is not supported. {reason}",
  "notice.unsupportedYet": "{device} is not supported yet.",
  // The runner's errors (session.ts), as they read in the Protocol log too.
  "error.disconnected": "device is disconnected",
  "error.noReply": "no reply to {bytes}",

  // Without WebHID (support.ts)
  "blocker.trySimulator": "You can still try a simulated device.",
  "blocker.insecure.notice": "Connecting to USB devices needs a secure page. Open DACctl over HTTPS or on localhost.",
  "blocker.insecure.intro":
    "USB devices can only be connected from a secure page; to use your DAC, open DACctl over HTTPS or on localhost.",
  "blocker.insecure.tip": "Connect device: needs HTTPS or localhost",
  "blocker.unsupported.notice":
    "This browser can't connect to USB devices: it has no WebHID. Use Chrome or Edge on a computer (Windows, macOS, Linux or ChromeOS); Firefox, Safari and the browsers on iPhone and iPad don't have it.",
  "blocker.unsupported.intro":
    "This browser can't connect to USB devices; to use your DAC, open DACctl in Chrome or Edge on a computer.",
  "blocker.unsupported.tip": "Connect device: not available in this browser",
  "blocker.unsupportedAndroid.notice":
    "This browser can't connect to USB devices: it has no WebHID. On Android, WebHID needs Chrome 158 or later on Android 17 or later. Update Chrome and Android if you can, or use Chrome or Edge on a computer.",
  "blocker.unsupportedAndroid.intro":
    "This browser can't connect to USB devices; to use your DAC, open DACctl in Chrome 158 or later on Android 17 or later, or in Chrome or Edge on a computer.",
  "blocker.unsupportedAndroid.tip": "Connect device: needs Chrome 158 or later on Android 17 or later",
  "blocker.blocked.notice": "This page is embedded in a way that blocks USB access. Open DACctl in its own tab to connect.",
  "blocker.blocked.intro":
    "USB access is blocked because DACctl is embedded in another page; to use your DAC, open it in its own tab.",
  "blocker.blocked.tip": "Connect device: blocked in this embedded page",

  // Sidebar (devices.ts)
  "sidebar.connected": "Connected",
  "sidebar.supported": "Supported",
  "sidebar.reread": "Re-read settings",
  "sidebar.disconnect": "Disconnect",
  "sidebar.helpLabel": "About Unverified models",
  "sidebar.help1":
    "Unverified models are built from the maker's official app but haven't been tested on a real device yet. They work the same: connect one and try it.",
  "sidebar.help2":
    "If you own one, please report what works and what doesn't. Once someone confirms a model on a real device, it becomes Verified.",
  "sidebar.reportDevice": "Report a device on GitHub",
  "sidebar.firmware": "firmware {version}",

  // Start screen (start.ts)
  "start.eyebrow": "USB DACs and amps · {brands}",
  "start.title": "Tune your DAC from a browser tab",
  "start.lead":
    "Gain, digital filter, channel balance and parametric EQ for {count} models. Works in Chrome or Edge on a computer; nothing to install.",
  "start.tryHeroSimulator": "Try the {name} simulator",
  "start.factRead": "Reads the current settings first and writes nothing until you change something.",
  "start.factApply": "Most settings change right away; EQ band edits wait until you press {apply}.",
  "start.factSimulatorsAll": "No device at hand? Every model below opens in a simulator.",
  "start.factSimulatorsSome": "No device at hand? Try a simulator below.",
  "start.previewLabel": "What a device page looks like · {name} simulator",
  "start.keyDevice": "On the device",
  "start.keyEdit": "Your edit, sent when you press {apply}",
  "start.previewAlt":
    "Example of a device page: the {name}'s parametric EQ with an edit, drawn as a solid line over the dashed curve on the device. The edit is sent only when you press {apply}.",
  "start.settingsTitle": "Settings you can change",
  "start.settingsNote": "Which ones depends on the model: each page shows only what that device has.",
  "start.chipGain": "Gain",
  "start.chipFilter": "Digital filter",
  "start.chipBalance": "Channel balance",
  "start.chipPeq": "Parametric EQ",
  "start.chipPresets": "Presets",
  "start.chipGlobalGain": "Global gain",
  "start.chipCoaxial": "Coaxial output",
  "start.chipVolume": "Volume",
  "start.low": "Low",
  "start.high": "High",
  "start.devices": "Devices",
  "start.findModel": "Find your model",
  "start.allBrands": "All brands",
  "start.brand": "Brand",
  "start.connect": "Connect",
  "start.connectModel": "Connect {name}",
  "start.trySimulator": "Try simulator",
  "start.trySimulatorFor": "Try simulator for {name}",
  "start.verifiedNote": "Tested on a real device.",
  "start.unverifiedNote":
    "Built from the maker's official app, not yet tested on real hardware. Click one for its page; {simulator} opens its simulator.",
  "start.noMatch": "No model matches.",
  "start.resetFilters": "Reset filters",
  "start.shown": { one: "{count} model shown.", other: "{count} models shown." },
  "start.footnote": {
    one: "Not on the list? {count} model is known not to work yet; {unsupported} in the sidebar says why.",
    other: "Not on the list? {count} models are known not to work yet; {unsupported} in the sidebar says why.",
  },

  // What a model offers, on the Verified cards (controlSummary)
  "summary.peq": "{bands}-band PEQ",
  "summary.gain": "Gain",
  "summary.digitalFilter": "Digital filter",
  "summary.digitalDsdFilter": "Digital & DSD filter",
  "summary.balance": "Balance",
  "summary.volume": "Volume",
  "summary.pcmTrim": "PCM trim",
  "summary.coaxial": "Coaxial out",
  "summary.presets": "Presets",
  "summary.globalGain": "Global gain",

  // The home page's links to the brand pages (start.ts)
  "start.brandLinks": "Brand pages",

  // Brand, model and not-found pages (pages.ts)
  "page.breadcrumb": "Breadcrumb",
  "page.brandTitle": "{brand} web control",
  "page.modelTitle": "{brand} {name} web control",
  "page.modelLead":
    "Change the settings of the {brand} {name} from Chrome or Edge on your Windows PC, Mac or Linux computer: {features}. No extra driver or app to install.",
  "page.alsoWritten": "Also written {names}.",
  "page.alsoKnown": "Also known as {names}.",
  "page.controlsTitle": "What you can change on the {name}",
  "page.toggle": "On or off",
  "page.status": "Shown only",
  "page.range": "{min} to {max}",
  "page.peq": "Parametric EQ (PEQ)",
  "page.peqValue": "{bands} bands, {freqMin} to {freqMax}, gain {gainMin} to {gainMax}, Q {qMin} to {qMax}",
  "page.peqFilters": "EQ filter types",
  "page.officialPresets": "Official EQ presets",
  "page.myPresets": "Your own EQ presets",
  "page.myPresetsValue": "Saved in this browser; export and import them as files",
  "page.statusTitle": "Status",
  "page.verifiedBody": "Tested with DACctl on a real {name}.",
  "page.unverifiedBody":
    "Built from the protocol of the maker's official app, but not yet confirmed on a real device. It works the same way: if you own one, please try it and report what works and what doesn't.",
  "page.needTitle": "What you need",
  "page.needBrowser": "Chrome, Edge or another browser with WebHID, on a computer with Windows, macOS, Linux or ChromeOS.",
  "page.needUsb": "The {name}, connected over USB.",
  "page.needNothing": "Nothing to install: no driver, no app, no account.",
  "page.faqTitle": "Questions",
  "page.faqDriverQ": "Do I need to install a driver?",
  "page.faqDriverA":
    "No. DACctl isn't a driver or a desktop app: it's a web app, a control panel for your device that runs in the browser. Sound keeps playing through the USB audio driver built into Windows, macOS and Linux; DACctl only changes the device's settings.",
  "page.faqBrowserQ": "Does it work on a phone, or in Safari or Firefox?",
  "page.faqBrowserA":
    "Not on iPhone or iPad, nor in Safari or Firefox: they have no WebHID, so they can't reach USB devices. On Android, Chrome has WebHID from version 158 on Android 17 or later, but on the phone DACctl was tried on, Chrome doesn't open its device picker yet. The simulator works in any browser.",
  "page.faqOfficialQ": "Is this {brand}'s official app?",
  "page.faqOfficialA": "No. DACctl is an unofficial, open-source project, not affiliated with or endorsed by {brand}.",
  "page.officialAlt": "{brand}'s own app for these devices is {app}; DACctl is an unofficial alternative that works with several brands in one place.",
  "page.moreModels": "Other {brand} models",
  "page.allModels": "All {brand} models",
  "page.brandEyebrow": { one: "{count} supported model", other: "{count} supported models" },
  "page.brandLead":
    "Change the settings of {brand} USB DACs, amps and more from Chrome or Edge on your PC or Mac: {features}. No extra driver or app to install.",
  "page.brandNone":
    "DACctl can't control any {brand} model yet. These are the models looked into so far, each with the reason.",
  "page.unsupportedTitle": "Not supported yet",
  "page.unsupportedNote": "Known not to work with DACctl for now, and why.",
  "page.otherBrands": "Other brands",
  "page.featurePeq": "parametric EQ",
  "page.featureGain": "gain",
  "page.featureFilter": "digital filter",
  "page.featureBalance": "channel balance",
  "page.featureVolume": "volume",
  "page.featurePresets": "EQ presets",
  "page.featureSettings": "its settings",
  "page.legal": "DACctl is an unofficial, open-source project. Brand and product names are trademarks of their owners.",
  "page.source": "Source code on GitHub",
  "page.notFoundTitle": "Page not found",
  "page.notFoundBody": "There's no page at this address. Pick a brand or go to the home page.",
  "page.notFoundHome": "Go to the home page",

  // Page titles and descriptions for search engines and link previews (seo.ts)
  "meta.homeTitle": "DACctl: web control for USB DACs and amps in Chrome",
  "meta.homeDescription":
    "Change the EQ and settings of your USB DAC, amp or dongle from Chrome or Edge on a PC or Mac, with no extra driver or app to install. Free, open source and unofficial. Works with {brands}.",
  "meta.brandTitle": "{brand} web control: EQ and settings in Chrome | DACctl",
  "meta.brandDescription":
    "Change the settings of {brand} models ({models}) from Chrome or Edge on your PC or Mac: {features}. No extra driver or app to install.",
  "meta.brandNoneTitle": "{brand} web control: not supported yet | DACctl",
  "meta.brandNoneDescription": "Why DACctl can't control {brand} models yet: {models}.",
  "meta.modelTitle": "{brand} {name} web control: {features} | DACctl",
  "meta.modelDescription":
    "Control the {brand} {name} from Chrome or Edge on your PC or Mac: {features}. No extra driver or app to install. Unofficial, free and open source.",
  "meta.notFoundTitle": "Page not found | DACctl",
  "meta.logoAlt": "DACctl logo",
  "meta.browserRequirements": "Requires WebHID: Chrome or Edge on a computer",
  "meta.andMore": "{list} and more",

  // Settings (controls.ts)
  "setting.centre": "Centre",
  "setting.left": "L {value}",
  "setting.right": "R {value}",
  "setting.stepUp": "{setting} up",
  "setting.stepDown": "{setting} down",
  "setting.keepOne": "Keep at least one item selected",
  "setting.volumeJump": "Raise the volume from {from} to {to} at once? Lower the volume of your headphones or downstream equipment first if you are not sure.",
  "notice.actionFailed": "Could not do this: {error}",

  // EQ panel (eq.ts)
  "eq.title": "Parametric EQ",
  "eq.response": "EQ response",
  "eq.switch": "EQ",
  "eq.rename": "Rename",
  "eq.renamePrompt": "New name (printable ASCII, up to {max} bytes):",
  "eq.newPreset": "New config",
  "eq.newPresetConfirm": "Create a new config on the device, a copy of the selected one, and switch to it?",
  "eq.preset": "EQ preset",
  "eq.statusReading": "Reading…",
  "eq.statusOff": "EQ off",
  "eq.statusEdited": "Edited, not applied",
  "eq.statusOnDevice": "On the device: {name}",
  "eq.nameEdited": "{name} (edited)",
  "eq.nameCustom": "Custom #{index}",
  "eq.nameUnsaved": "Unsaved EQ",
  "eq.builtIn": "Built-in",
  "eq.user": "User",
  "eq.official": "Official",
  "eq.myPresets": "My presets",
  "eq.aUserPreset": "a user preset",
  "eq.hintOffSwitch": "The EQ is off. Turn it on to choose a preset or edit one.",
  "eq.hintOffDevice": "The EQ is off on the device.",
  "eq.hintReadOnly": "Built-in presets are read-only. Choose {names} to edit.",
  "eq.save": "Save",
  "eq.saveAs": "Save as…",
  "eq.delete": "Delete",
  "eq.export": "Export",
  "eq.import": "Import",
  "eq.presetName": "Preset name",
  "eq.defaultName": "My EQ",
  "eq.confirmReplace": 'Replace the preset "{name}"?',
  "eq.confirmDelete": 'Delete the preset "{name}"?',
  "eq.saved": 'Saved "{name}" in this browser. Apply it to store it on the device.',
  "eq.savedAs": 'Saved "{name}" (#{index}) in this browser. Apply it to store it on the device.',
  "eq.deleted": 'Deleted "{name}".',
  "eq.imported": { one: "Imported {count} preset.", other: "Imported {count} presets." },
  "eq.sliders": "Sliders",
  "eq.table": "Table",
  "eq.gain": "Gain",
  "eq.q": "Q",
  "eq.unitGain": "Gain (dB)",
  "eq.unitQ": "Q value",
  "eq.bandFilter": "Band {band} filter",
  "eq.columnType": "Type",
  "eq.columnFreq": "Freq (Hz)",
  "eq.columnGain": "Gain (dB)",
  "eq.globalGain": "Global Gain (dB)",
  "eq.apply": "Apply to device",
  "eq.revert": "Revert",
  "eq.flat": "Flat",
  "eq.applying": "Applying…",
  "eq.notTaken": "The device did not take every change. Apply again.",
  "eq.appliedTo": "Applied to {preset} and saved on the device.",
  "eq.applied": "Applied and saved on the device.",
  "eq.problemPreamp": "Global gain must be {min} to {max} dB.",
  "eq.problemFreq": "Band {band}: frequency must be {min} to {max} Hz.",
  "eq.problemGain": "Band {band}: gain must be {min} to {max} dB.",
  "eq.problemQ": "Band {band}: Q must be {min} to {max}.",
  "eq.filterPeaking": "Peak",
  "eq.filterLowShelf": "Low shelf",
  "eq.filterHighShelf": "High shelf",
  "eq.filterBandPass": "Band pass",
  "eq.filterLowPass": "Low pass",
  "eq.filterHighPass": "High pass",
  "eq.filterAllPass": "All pass",

  // Preset files (presets.ts)
  "presets.noNumbers": "No preset numbers left. Delete a preset first.",
  "presets.notJson": "This file is not JSON.",
  "presets.notPresetFile": "This is not a dacctl preset file.",
  "presets.otherDevice": "These presets are for another device ({model}).",

  // TOPPING PEQ: EQs written as the user edits, with their channels apart (eq.ts). The official editor's words where it
  // has them (the clipping warning, the mode switch, the reset).
  "eq.channels": "Channels",
  "eq.channelBoth": "L+R",
  "eq.channelLeft": "L",
  "eq.channelRight": "R",
  "eq.mergeTitle": "Switch mode confirmation",
  "eq.mergeBody": "After switching to L+R mode, right-channel filter settings will be discarded and replaced by left-channel settings. Continue?",
  "eq.bandOn": "Band {band} on",
  "eq.columnOn": "On",
  "eq.clipping": "The combined filter curve exceeds 0 dB. Overload clipping can distort the sound; adjust the settings.",
  "eq.reset": "Reset",
  "eq.resetConfirm": "Reset all parameters of current config? This will overwrite the current config on the device.",
  "eq.statusWriting": "Writing to the device…",
  "eq.deletePreset": "Delete config",
  "eq.deletePresetConfirm": 'Delete the config "{name}" from the device? This cannot be undone.',
  "eq.hintOffPick": "The EQ is off. Turn it on, or choose a config to turn it on with that config.",
} as const satisfies Readonly<Record<string, Message>>;

export type MessageKey = keyof typeof en;

/**
 * Korean, in 해요체. The words follow the docs: 장치, 연결, 적용 ("Apply to device" is 장치에 적용),
 * 시뮬레이터, 실기기.
 */
const ko: Readonly<Record<MessageKey, Message>> = {
  "shell.home": "DACctl 홈",
  "shell.devices": "장치 목록",
  "shell.collapse": "사이드바 접기",
  "shell.expand": "사이드바 펼치기",
  "shell.toDark": "어두운 테마로 바꾸기",
  "shell.toLight": "밝은 테마로 바꾸기",
  "shell.langUnapplied":
    "장치에 적용하지 않은 EQ 편집이 있어요. 언어를 바꾸면 페이지를 다시 불러오기 때문에 편집한 내용이 사라져요. 그래도 바꿀까요?",
  "connect.device": "장치 연결",
  "log.title": "프로토콜 로그",
  "log.copy": "복사",
  "log.clear": "지우기",

  "status.verified": "Verified",
  "status.unverified": "Unverified",
  "status.unsupported": "Unsupported",

  "device.firmware": "펌웨어 {version}",
  "device.connected": "연결됨",
  "device.simulated": "시뮬레이터",
  "device.reading": "읽는 중…",
  "device.reconnecting": "다시 연결하는 중…",
  "device.notConnected": "연결 안 됨",
  "callout.title": "Unverified 모델",
  "callout.body": "이 모델은 아직 실기기에서 확인하지 않았어요. 써 보셨다면 무엇이 되고 무엇이 안 되는지 알려 주세요.",
  "callout.report": "GitHub에 보고하기",
  "callout.howto": "페이지 맨 아래의 {log}를 열고 {copy}를 눌러 보고에 붙여 넣어 주세요.",

  "notice.setFailed": "설정을 바꾸지 못했어요: {error}",
  "notice.unanswered":
    "장치 상태 조회 {count}개에 응답이 없었어요. 그 조회에 달린 설정은 계속 비활성 상태로 남아요. 장치를 다시 연결하면 나아질 수 있어요.",
  "notice.lost": "설정을 읽는 중에 장치 연결이 끊겼어요: {error}",
  "notice.reconnecting": "{name}: 이 설정을 바꾸면 USB 연결이 잠시 끊겼다가 다시 연결돼요. 다시 연결하는 중…",
  "notice.reconnectFailed": "{name}: {seconds}초 안에 다시 연결되지 않았어요. 장치를 다시 연결해 주세요.",
  "notice.openFailed": "{name} 장치를 열지 못했어요: {error}. 다른 탭이나 앱(제조사 웹앱 등)이 쓰고 있을 수 있어요.",
  "notice.openFailedUnnamed": "장치를 열지 못했어요: {error}. 다른 탭이나 앱(제조사 웹앱 등)이 쓰고 있을 수 있어요.",
  "notice.pickerFailed": "장치 선택 창을 열지 못했어요: {error}",
  "notice.connectFailed": "연결하지 못했어요: {error}.",
  "notice.noPicker":
    "브라우저가 장치 선택 창을 열지 않았어요. 이 사이트의 설정('HID 기기')이나 브라우저 정책이 HID 장치 접근을 막고 있을 수 있어요.",
  "notice.noPickerAndroid": "이 휴대폰의 브라우저가 장치 선택 창을 열지 않았어요.",
  "notice.androidHint": "Android에서 WebHID는 Android 17 이상의 Chrome 158 이상이 필요하고, 아직 모든 휴대폰에서 되지는 않을 수 있어요.",
  "notice.androidHintVersions":
    "Android에서 WebHID는 Android 17 이상의 Chrome 158 이상이 필요하고, 아직 모든 휴대폰에서 되지는 않을 수 있어요(이 휴대폰: {versions}).",
  "notice.deviceIds": "{name} (VID {vid}, PID {pid})",
  "notice.unnamedDevice": "이름 없는 장치",
  "notice.unsupported": "지원하지 않는 장치예요: {device}. {reason}",
  "notice.unsupportedYet": "아직 지원하지 않는 장치예요: {device}.",
  "error.disconnected": "장치 연결이 끊겼어요",
  "error.noReply": "장치가 {bytes}에 응답하지 않았어요",

  "blocker.trySimulator": "시뮬레이터 장치는 그래도 써 볼 수 있어요.",
  "blocker.insecure.notice": "USB 장치를 연결하려면 보안 페이지여야 해요. DACctl을 HTTPS나 localhost로 여세요.",
  "blocker.insecure.intro": "USB 장치는 보안 페이지에서만 연결할 수 있으니, DAC를 쓰려면 DACctl을 HTTPS나 localhost로 여세요.",
  "blocker.insecure.tip": "장치 연결: HTTPS나 localhost가 필요해요",
  "blocker.unsupported.notice":
    "이 브라우저에는 WebHID가 없어서 USB 장치에 연결할 수 없어요. 컴퓨터(Windows, macOS, Linux, ChromeOS)의 Chrome이나 Edge를 쓰세요. Firefox, Safari와 iPhone·iPad의 브라우저에는 WebHID가 없어요.",
  "blocker.unsupported.intro": "이 브라우저는 USB 장치에 연결할 수 없으니, DAC를 쓰려면 컴퓨터의 Chrome이나 Edge에서 DACctl을 여세요.",
  "blocker.unsupported.tip": "장치 연결: 이 브라우저에서는 쓸 수 없어요",
  "blocker.unsupportedAndroid.notice":
    "이 브라우저에는 WebHID가 없어서 USB 장치에 연결할 수 없어요. Android에서는 Android 17 이상의 Chrome 158 이상에 WebHID가 있어요. 할 수 있다면 Chrome과 Android를 업데이트하거나, 컴퓨터의 Chrome이나 Edge를 쓰세요.",
  "blocker.unsupportedAndroid.intro":
    "이 브라우저는 USB 장치에 연결할 수 없으니, DAC를 쓰려면 Android 17 이상의 Chrome 158 이상이나 컴퓨터의 Chrome·Edge에서 DACctl을 여세요.",
  "blocker.unsupportedAndroid.tip": "장치 연결: Android 17 이상의 Chrome 158 이상이 필요해요",
  "blocker.blocked.notice": "이 페이지는 USB 접근을 막는 방식으로 다른 페이지 안에 들어 있어요. 연결하려면 DACctl을 새 탭에서 따로 여세요.",
  "blocker.blocked.intro": "DACctl이 다른 페이지 안에 들어 있어서 USB 접근이 막혔으니, DAC를 쓰려면 새 탭에서 따로 여세요.",
  "blocker.blocked.tip": "장치 연결: 다른 페이지 안에서는 막혀 있어요",

  "sidebar.connected": "연결됨",
  "sidebar.supported": "지원 모델",
  "sidebar.reread": "설정 다시 읽기",
  "sidebar.disconnect": "연결 끊기",
  "sidebar.helpLabel": "Unverified 모델 안내",
  "sidebar.help1":
    "Unverified 모델은 제조사 공식 앱을 바탕으로 만들었지만 아직 실기기에서 확인하지 않았어요. 동작은 같으니 연결해서 써 보세요.",
  "sidebar.help2": "갖고 계시다면 무엇이 되고 무엇이 안 되는지 알려 주세요. 누군가 실기기에서 확인하면 그 모델은 Verified가 돼요.",
  "sidebar.reportDevice": "GitHub에 장치 보고하기",
  "sidebar.firmware": "펌웨어 {version}",

  "start.eyebrow": "USB DAC·앰프 · {brands}",
  "start.title": "브라우저 탭에서 DAC 설정을 바꾸세요",
  "start.lead":
    "{count}개 모델의 게인, 디지털 필터, 채널 밸런스, 파라메트릭 EQ를 바꿀 수 있어요. 컴퓨터의 Chrome이나 Edge에서 바로 쓰고, 설치할 것은 없어요.",
  "start.tryHeroSimulator": "{name} 시뮬레이터 열기",
  "start.factRead": "먼저 현재 설정을 읽고, 직접 바꾸기 전에는 아무것도 쓰지 않아요.",
  "start.factApply": "대부분의 설정은 바로 바뀌고, EQ 밴드 편집은 {apply}을 눌러야 반영돼요.",
  "start.factSimulatorsAll": "장치가 없나요? 아래의 모든 모델을 시뮬레이터로 열 수 있어요.",
  "start.factSimulatorsSome": "장치가 없나요? 아래에서 시뮬레이터를 열어 보세요.",
  "start.previewLabel": "장치 페이지 미리 보기 · {name} 시뮬레이터",
  "start.keyDevice": "장치에 있는 EQ",
  "start.keyEdit": "편집한 EQ, {apply}을 누르면 보내요",
  "start.previewAlt":
    "장치 페이지 예시: {name}의 파라메트릭 EQ를 편집한 모습이에요. 편집한 곡선은 실선, 장치에 있는 곡선은 점선으로 그려요. 편집한 값은 {apply}을 눌러야 보내요.",
  "start.settingsTitle": "바꿀 수 있는 설정",
  "start.settingsNote": "모델마다 달라요. 장치 페이지에는 그 장치에 있는 설정만 나와요.",
  "start.chipGain": "게인",
  "start.chipFilter": "디지털 필터",
  "start.chipBalance": "채널 밸런스",
  "start.chipPeq": "파라메트릭 EQ",
  "start.chipPresets": "프리셋",
  "start.chipGlobalGain": "전체 게인",
  "start.chipCoaxial": "동축 출력",
  "start.chipVolume": "볼륨",
  "start.low": "낮음",
  "start.high": "높음",
  "start.devices": "장치",
  "start.findModel": "모델 찾기",
  "start.allBrands": "모든 브랜드",
  "start.brand": "브랜드",
  "start.connect": "연결",
  "start.connectModel": "{name} 연결",
  "start.trySimulator": "시뮬레이터 열기",
  "start.trySimulatorFor": "{name} 시뮬레이터 열기",
  "start.verifiedNote": "실기기에서 확인했어요.",
  "start.unverifiedNote":
    "제조사 공식 앱을 바탕으로 만들었고, 아직 실기기에서 확인하지 않았어요. 누르면 모델 페이지로 가고, {simulator} 버튼은 시뮬레이터를 열어요.",
  "start.noMatch": "맞는 모델이 없어요.",
  "start.resetFilters": "필터 초기화",
  "start.shown": "모델 {count}개가 표시돼요.",
  "start.footnote": "목록에 없나요? 아직 쓸 수 없는 모델 {count}개는 사이드바의 {unsupported}에서 이유를 볼 수 있어요.",

  "summary.peq": "{bands}밴드 PEQ",
  "summary.gain": "게인",
  "summary.digitalFilter": "디지털 필터",
  "summary.digitalDsdFilter": "디지털·DSD 필터",
  "summary.balance": "밸런스",
  "summary.volume": "볼륨",
  "summary.pcmTrim": "PCM 트림",
  "summary.coaxial": "동축 출력",
  "summary.presets": "프리셋",
  "summary.globalGain": "전체 게인",

  "start.brandLinks": "브랜드별 페이지",

  "page.breadcrumb": "이동 경로",
  "page.brandTitle": "{brand} 웹 컨트롤",
  "page.modelTitle": "{brand} {name} 웹 컨트롤",
  "page.modelLead":
    "Windows·macOS·Linux 컴퓨터의 Chrome이나 Edge에서 {brand} {name} 설정을 바꿀 수 있어요: {features}. 별도 드라이버나 앱을 설치할 필요가 없어요.",
  "page.alsoWritten": "다른 표기: {names}",
  "page.alsoKnown": "국내 표기: {names}",
  "page.controlsTitle": "{name}에서 바꿀 수 있는 것",
  "page.toggle": "켜기·끄기",
  "page.status": "표시만",
  "page.range": "{min}부터 {max}까지",
  "page.peq": "파라메트릭 EQ(PEQ)",
  "page.peqValue": "{bands}밴드, {freqMin}~{freqMax}, 게인 {gainMin}~{gainMax}, Q {qMin}~{qMax}",
  "page.peqFilters": "EQ 필터 종류",
  "page.officialPresets": "공식 EQ 프리셋",
  "page.myPresets": "나만의 EQ 프리셋",
  "page.myPresetsValue": "이 브라우저에 저장하고, 파일로 내보내고 가져올 수 있어요",
  "page.statusTitle": "검증 상태",
  "page.verifiedBody": "실제 {name}에서 DACctl로 확인했어요.",
  "page.unverifiedBody":
    "제조사 공식 앱의 프로토콜을 바탕으로 만들었지만 아직 실기기에서 확인하지 않았어요. 동작은 같으니, 갖고 계시다면 써 보시고 무엇이 되고 무엇이 안 되는지 알려 주세요.",
  "page.needTitle": "필요한 것",
  "page.needBrowser": "WebHID를 지원하는 컴퓨터 브라우저: Windows, macOS, Linux, ChromeOS의 Chrome이나 Edge.",
  "page.needUsb": "USB로 연결한 {name}.",
  "page.needNothing": "설치할 것은 없어요: 드라이버도, 앱도, 계정도 필요 없어요.",
  "page.faqTitle": "자주 묻는 질문",
  "page.faqDriverQ": "드라이버를 설치해야 하나요?",
  "page.faqDriverA":
    "아니요. DACctl은 웹 드라이버나 PC 프로그램이 아니라, 브라우저에서 여는 웹 앱(웹 콘솔)이에요. 소리는 Windows·macOS·Linux에 들어 있는 USB 오디오 드라이버로 그대로 나오고, DACctl은 장치 설정만 바꿔요.",
  "page.faqBrowserQ": "휴대폰이나 Safari, Firefox에서도 되나요?",
  "page.faqBrowserA":
    "iPhone·iPad와 Safari, Firefox에서는 연결이 안 돼요: WebHID가 없어서 USB 장치에 닿을 수 없어요. Android에서는 Android 17 이상의 Chrome 158 이상에 WebHID가 있지만, DACctl로 시험해 본 휴대폰에서는 아직 Chrome이 장치 선택 창을 열지 않아요. 시뮬레이터는 어느 브라우저에서나 열려요.",
  "page.faqOfficialQ": "{brand} 공식 앱인가요?",
  "page.faqOfficialA": "아니요. DACctl은 비공식 오픈소스 프로젝트이고, 제조사({brand})와 제휴하거나 보증받지 않았어요.",
  "page.officialAlt": "{brand}의 공식 앱({app}) 대신 여러 브랜드를 한곳에서 쓰는 비공식 대안이에요.",
  "page.moreModels": "다른 {brand} 모델",
  "page.allModels": "{brand} 모델 전체",
  "page.brandEyebrow": "지원 모델 {count}개",
  "page.brandLead":
    "PC·맥의 Chrome이나 Edge에서 {brand} USB DAC·앰프 등의 설정을 바꿀 수 있어요: {features}. 별도 드라이버나 앱을 설치할 필요가 없어요.",
  "page.brandNone": "DACctl은 아직 {brand} 모델을 제어할 수 없어요. 지금까지 살펴본 모델과 그 이유예요.",
  "page.unsupportedTitle": "아직 지원하지 않는 모델",
  "page.unsupportedNote": "지금은 DACctl로 쓸 수 없는 모델과 그 이유예요.",
  "page.otherBrands": "다른 브랜드",
  "page.featurePeq": "파라메트릭 EQ",
  "page.featureGain": "게인",
  "page.featureFilter": "디지털 필터",
  "page.featureBalance": "채널 밸런스",
  "page.featureVolume": "볼륨",
  "page.featurePresets": "EQ 프리셋",
  "page.featureSettings": "장치 설정",
  "page.legal": "DACctl은 비공식 오픈소스 프로젝트예요. 브랜드와 제품 이름은 각 소유자의 상표예요.",
  "page.source": "GitHub의 소스 코드",
  "page.notFoundTitle": "페이지를 찾을 수 없어요",
  "page.notFoundBody": "이 주소에는 페이지가 없어요. 브랜드를 고르거나 홈으로 가세요.",
  "page.notFoundHome": "홈으로 가기",

  "meta.homeTitle": "DACctl: USB DAC·앰프 웹 컨트롤, 크롬에서 EQ 설정",
  "meta.homeDescription":
    "PC·맥의 크롬이나 엣지에서 USB DAC·앰프·동글의 EQ와 설정을 바꾸세요. 별도 드라이버나 앱 설치 없이 쓰는 무료 오픈소스 비공식 웹 앱이에요. 지원 브랜드: {brands}.",
  "meta.brandTitle": "{brand} 웹 컨트롤: 크롬에서 EQ·설정 바꾸기 | DACctl",
  "meta.brandDescription":
    "{brand} 모델({models})의 설정을 PC·맥의 크롬이나 엣지에서 바꾸세요: {features}. 별도 드라이버나 앱 설치 없이 쓰는 비공식 웹 앱이에요.",
  "meta.brandNoneTitle": "{brand} 웹 컨트롤: 아직 지원하지 않아요 | DACctl",
  "meta.brandNoneDescription": "DACctl로 아직 제어할 수 없는 {brand} 모델과 그 이유: {models}.",
  "meta.modelTitle": "{brand} {name} 웹 컨트롤: {features} | DACctl",
  "meta.modelDescription":
    "PC·맥의 크롬이나 엣지에서 {brand} {name} 설정을 바꾸세요: {features}. 별도 드라이버나 앱 설치 없이 쓰는 비공식 무료 웹 앱이에요.",
  "meta.notFoundTitle": "페이지를 찾을 수 없어요 | DACctl",
  "meta.logoAlt": "DACctl 로고",
  "meta.browserRequirements": "WebHID 필요: 컴퓨터의 Chrome이나 Edge",
  "meta.andMore": "{list} 등",

  "setting.centre": "중앙",
  "setting.left": "L {value}",
  "setting.right": "R {value}",
  "setting.stepUp": "{setting} 올리기",
  "setting.stepDown": "{setting} 내리기",
  "setting.keepOne": "항목을 하나 이상 선택해 두세요",
  "setting.volumeJump": "볼륨을 {from}에서 {to}로 한 번에 올릴까요? 확실하지 않으면 먼저 헤드폰이나 뒤에 연결한 기기의 볼륨을 낮추세요.",
  "notice.actionFailed": "실행하지 못했어요: {error}",

  "eq.title": "파라메트릭 EQ",
  "eq.response": "EQ 응답 곡선",
  "eq.switch": "EQ",
  "eq.rename": "이름 바꾸기",
  "eq.renamePrompt": "새 이름 (영문·숫자·기호, 최대 {max}바이트):",
  "eq.newPreset": "새 설정",
  "eq.newPresetConfirm": "선택한 설정을 복사해 장치에 새 설정을 만들고 그 설정으로 바꿀까요?",
  "eq.preset": "EQ 프리셋",
  "eq.statusReading": "읽는 중…",
  "eq.statusOff": "EQ 꺼짐",
  "eq.statusEdited": "편집됨, 아직 적용 안 함",
  "eq.statusOnDevice": "장치 설정: {name}",
  "eq.nameEdited": "{name} (편집됨)",
  "eq.nameCustom": "사용자 지정 #{index}",
  "eq.nameUnsaved": "저장하지 않은 EQ",
  "eq.builtIn": "내장",
  "eq.user": "사용자",
  "eq.official": "공식",
  "eq.myPresets": "내 프리셋",
  "eq.aUserPreset": "사용자 프리셋",
  "eq.hintOffSwitch": "EQ가 꺼져 있어요. 켜면 프리셋을 고르거나 편집할 수 있어요.",
  "eq.hintOffDevice": "장치의 EQ가 꺼져 있어요.",
  "eq.hintReadOnly": "내장 프리셋은 읽기 전용이에요. 편집은 {names}에서 할 수 있어요.",
  "eq.save": "저장",
  "eq.saveAs": "다른 이름으로 저장…",
  "eq.delete": "삭제",
  "eq.export": "내보내기",
  "eq.import": "가져오기",
  "eq.presetName": "프리셋 이름",
  "eq.defaultName": "내 EQ",
  "eq.confirmReplace": "‘{name}’ 프리셋을 덮어쓸까요?",
  "eq.confirmDelete": "‘{name}’ 프리셋을 삭제할까요?",
  "eq.saved": "‘{name}’ 프리셋을 이 브라우저에 저장했어요. 장치에도 저장하려면 장치에 적용을 누르세요.",
  "eq.savedAs": "‘{name}’(#{index}) 프리셋을 이 브라우저에 저장했어요. 장치에도 저장하려면 장치에 적용을 누르세요.",
  "eq.deleted": "‘{name}’ 프리셋을 삭제했어요.",
  "eq.imported": "프리셋 {count}개를 가져왔어요.",
  "eq.sliders": "슬라이더",
  "eq.table": "표",
  "eq.gain": "게인",
  "eq.q": "Q",
  "eq.unitGain": "게인 (dB)",
  "eq.unitQ": "Q 값",
  "eq.bandFilter": "밴드 {band} 필터",
  "eq.columnType": "종류",
  "eq.columnFreq": "주파수 (Hz)",
  "eq.columnGain": "게인 (dB)",
  "eq.globalGain": "전체 게인 (dB)",
  "eq.apply": "장치에 적용",
  "eq.revert": "되돌리기",
  "eq.flat": "플랫",
  "eq.applying": "적용하는 중…",
  "eq.notTaken": "장치가 일부 변경을 받아들이지 않았어요. 다시 적용해 주세요.",
  "eq.appliedTo": "{preset}에 적용하고 장치에 저장했어요.",
  "eq.applied": "적용하고 장치에 저장했어요.",
  "eq.problemPreamp": "전체 게인은 {min}~{max} dB 사이여야 해요.",
  "eq.problemFreq": "밴드 {band}: 주파수는 {min}~{max} Hz 사이여야 해요.",
  "eq.problemGain": "밴드 {band}: 게인은 {min}~{max} dB 사이여야 해요.",
  "eq.problemQ": "밴드 {band}: Q는 {min}~{max} 사이여야 해요.",
  "eq.filterPeaking": "피킹",
  "eq.filterLowShelf": "로우 셸프",
  "eq.filterHighShelf": "하이 셸프",
  "eq.filterBandPass": "밴드 패스",
  "eq.filterLowPass": "로우 패스",
  "eq.filterHighPass": "하이 패스",
  "eq.filterAllPass": "올 패스",

  "presets.noNumbers": "남은 프리셋 번호가 없어요. 먼저 프리셋을 하나 삭제하세요.",
  "presets.notJson": "JSON 파일이 아니에요.",
  "presets.notPresetFile": "dacctl 프리셋 파일이 아니에요.",
  "presets.otherDevice": "다른 장치({model})의 프리셋이에요.",

  // TOPPING PEQ (공식 편집기의 한국어 문구가 있는 것은 그대로)
  "eq.channels": "채널",
  "eq.channelBoth": "L+R",
  "eq.channelLeft": "L",
  "eq.channelRight": "R",
  "eq.mergeTitle": "모드 전환 확인",
  "eq.mergeBody": "L+R 모드로 전환하면 오른쪽 채널 필터 설정이 삭제되고 왼쪽 채널 설정으로 대체됩니다. 계속하시겠습니까?",
  "eq.bandOn": "밴드 {band} 켬",
  "eq.columnOn": "켬",
  "eq.clipping": "합성 필터 곡선이 0 dB를 초과했습니다. 과부하 클리핑으로 소리가 왜곡될 수 있으니 설정을 조정해 주세요.",
  "eq.reset": "초기화",
  "eq.resetConfirm": "현재 설정의 모든 매개변수를 초기화할까요? 장치의 현재 설정을 덮어씁니다.",
  "eq.statusWriting": "장치에 쓰는 중…",
  "eq.deletePreset": "설정 삭제",
  "eq.deletePresetConfirm": '장치에서 "{name}" 설정을 삭제할까요? 되돌릴 수 없어요.',
  "eq.hintOffPick": "EQ가 꺼져 있어요. 켜거나, 설정을 고르면 그 설정으로 켜져요.",
};

/** Every message, by language. */
export const CATALOGUES: Readonly<Record<Lang, Readonly<Record<MessageKey, Message>>>> = { en, ko };

/**
 * What the language button says, by the language it switches to, in that language: its tooltip and
 * accessible name.
 */
export const SWITCH_TO: Readonly<Record<Lang, string>> = { en: "View in English", ko: "한국어로 보기" };

/** The page's language, set before the first paint by index.html; English outside a page. */
export const lang: Lang = typeof document !== "undefined" && document.documentElement.lang === "ko" ? "ko" : "en";

/** `message` in `language`: the plural form for `params.count`, with every `{name}` filled from `params`. */
export function translate(language: Lang, key: MessageKey, params: Params = {}): string {
  return fill(pick(language, CATALOGUES[language][key], params), params);
}

/** A message in the page's language. */
export function t(key: MessageKey, params?: Params): string {
  return translate(lang, key, params);
}

/**
 * A message in the page's language as text and nodes, for messages with an element inside, such as a
 * button or bold words: each `{name}` whose param is a node becomes that node.
 */
export function tNodes(key: MessageKey, params: Readonly<Record<string, string | number | Node>>): (string | Node)[] {
  const text: Record<string, string | number> = {};
  for (const [name, value] of Object.entries(params)) if (typeof value !== "object") text[name] = value;
  return fill(pick(lang, CATALOGUES[lang][key], text), text)
    .split(/(\{\w+\})/)
    .filter((part) => part !== "")
    .map((part) => {
      const value = /^\{\w+\}$/.test(part) ? params[part.slice(1, -1)] : undefined;
      return typeof value === "object" ? value : part;
    });
}

/**
 * A message in `language` as markup, for the pre-rendered views (html.ts): the text is escaped, and each
 * `{name}` whose param is `Html` becomes that markup.
 */
export function translateHtml(language: Lang, key: MessageKey, params: Readonly<Record<string, string | number | Html>> = {}): Html {
  const text: Record<string, string | number> = {};
  for (const [name, value] of Object.entries(params)) if (!(value instanceof Html)) text[name] = value;
  const parts = fill(pick(language, CATALOGUES[language][key], text), text).split(/(\{\w+\})/);
  return new Html(
    parts
      .map((part) => {
        const value = /^\{\w+\}$/.test(part) ? params[part.slice(1, -1)] : undefined;
        return value instanceof Html ? value.html : escapeHtml(part);
      })
      .join(""),
  );
}

/** The `{name}` placeholders of a message, in all its forms. */
export function placeholders(message: Message): Set<string> {
  const forms = typeof message === "string" ? [message] : [message.one, message.other];
  return new Set(forms.flatMap((form) => [...form.matchAll(/\{(\w+)\}/g)].map((m) => m[1])));
}

function pick(language: Lang, message: Message, params: Params): string {
  if (typeof message === "string") return message;
  const count = Number(params.count);
  return new Intl.PluralRules(language).select(count) === "one" ? message.one : message.other;
}

function fill(message: string, params: Params): string {
  return message.replace(/\{(\w+)\}/g, (whole, name: string) => (name in params ? String(params[name]) : whole));
}

/**
 * Fills index.html's static text in the page's language: `data-i18n` gives an element's text,
 * `data-i18n-label` its `aria-label` and `data-i18n-tip` its tooltip (`data-tip`).
 */
export function applyStaticText(root: ParentNode = document): void {
  const known = (key: string | undefined): key is MessageKey => key !== undefined && key in en;
  for (const node of root.querySelectorAll<HTMLElement>("[data-i18n], [data-i18n-label], [data-i18n-tip]")) {
    const { i18n, i18nLabel, i18nTip } = node.dataset;
    if (known(i18n)) node.textContent = t(i18n);
    if (known(i18nLabel)) node.setAttribute("aria-label", t(i18nLabel));
    if (known(i18nTip)) node.dataset.tip = t(i18nTip);
  }
}
