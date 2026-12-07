import { describe, expect, it } from "vitest";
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
  PICKER_MIN_MS,
  pickerShown,
} from "../src/connect-text.ts";
import type { Platform } from "../src/platform.ts";

/** The phone of the real-device check (2026-12-07): Galaxy Z Fold7, Android 17.0.0, Chrome 158.0.8127.107. */
const ANDROID: Platform = {
  source: "userAgentData",
  android: true,
  browser: { name: "Google Chrome", version: "158.0.8127.107" },
  os: "Android",
  osVersion: "17.0.0",
  mobile: true,
  userAgent: "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/158.0.0.0 Mobile Safari/537.36",
};
/** Android, before the browser gave its versions. */
const ANDROID_UNKNOWN: Platform = { ...ANDROID, browser: null, osVersion: null };
const DESKTOP: Platform = { ...ANDROID, android: false, os: "macOS", osVersion: "15.5.0", mobile: false };

const BTR25 = { productName: "FIIO BTR25", vendorId: 0x2972, productId: 0x0095 };

describe("log lines", () => {
  it("count with plurals", () => {
    expect(count(1, "filter")).toBe("1 filter");
    expect(count(0, "granted device")).toBe("0 granted devices");
    expect(count(4, "filter")).toBe("4 filters");
  });

  it("write USB ids as the notices do", () => {
    expect(hex4(0x2972)).toBe("0x2972");
    expect(hex4(0xa)).toBe("0x000A");
  });

  it("name an error by its DOMException name", () => {
    expect(errorText(new DOMException("WebHID is not supported.", "NotSupportedError"))).toBe(
      "NotSupportedError: WebHID is not supported.",
    );
    expect(errorText(new DOMException("", "NotAllowedError"))).toBe("NotAllowedError");
    expect(errorText(new TypeError("bad filter"))).toBe("TypeError: bad filter");
    expect(errorText("oops")).toBe("oops");
  });

  it("give times in whole milliseconds", () => {
    expect(after(2.4)).toBe("after 2 ms");
    expect(after(1043.6)).toBe("after 1044 ms");
  });

  it("describe a device by product string and USB ids", () => {
    expect(deviceText(BTR25)).toBe('"FIIO BTR25" (VID 0x2972, PID 0x0095)');
    expect(deviceText({ productName: "", vendorId: 1, productId: 2 })).toBe("unnamed device (VID 0x0001, PID 0x0002)");
  });

  it("say what the picker returned, how soon, and when it can't have opened", () => {
    // The Galaxy Z Fold7: no device in 2 to 3 ms, and no picker on screen.
    expect(chosenLine([], 2)).toBe("requestDevice: no device chosen (after 2 ms): no picker opened");
    expect(chosenLine([], 1043)).toBe("requestDevice: no device chosen (after 1043 ms)");
    expect(chosenLine([BTR25], 3120)).toBe('requestDevice: 1 device chosen (after 3120 ms): "FIIO BTR25" (VID 0x2972, PID 0x0095)');
    expect(chosenLine([BTR25, BTR25], 900)).toMatch(/^requestDevice: 2 devices chosen \(after 900 ms\): "FIIO BTR25" .*, "FIIO BTR25" /);
  });
});

describe("pickerShown", () => {
  it("takes an empty result sooner than PICKER_MIN_MS for a picker that never opened", () => {
    expect(PICKER_MIN_MS).toBe(250);
    expect(pickerShown(0, 2)).toBe(false);
    expect(pickerShown(0, PICKER_MIN_MS - 1)).toBe(false);
    expect(pickerShown(0, PICKER_MIN_MS)).toBe(true);
    expect(pickerShown(0, 1043)).toBe(true);
    // A chosen device means a picker, however quick (as a test fake can be).
    expect(pickerShown(1, 2)).toBe(true);
  });
});

describe("noDeviceNotice", () => {
  it("says nothing when the user closed the picker, on any platform", () => {
    for (const platform of [DESKTOP, ANDROID, ANDROID_UNKNOWN]) {
      for (const lang of ["en", "ko"] as const) {
        expect(noDeviceNotice(PICKER_MIN_MS, platform, lang)).toBeNull();
        expect(noDeviceNotice(1043, platform, lang)).toBeNull();
      }
    }
  });

  it("says plainly that a computer's browser did not open its picker, and what may block it", () => {
    expect(noDeviceNotice(2, DESKTOP, "en")).toBe(
      "The browser did not open its device picker. Access to HID devices may be blocked in this site's settings (HID devices) or by a browser policy.",
    );
    expect(noDeviceNotice(2, DESKTOP, "ko")).toBe(
      "브라우저가 장치 선택 창을 열지 않았어요. 이 사이트의 설정('HID 기기')이나 브라우저 정책이 HID 장치 접근을 막고 있을 수 있어요.",
    );
  });

  it("tells Android what WebHID needs there, with the phone's versions", () => {
    expect(noDeviceNotice(2, ANDROID, "en")).toBe(
      "The browser on this phone did not open its device picker. On Android, WebHID needs Chrome 158 or later on Android 17 or later, and may not work on every phone yet (this phone: Android 17, Chrome 158).",
    );
    expect(noDeviceNotice(2, ANDROID, "ko")).toBe(
      "이 휴대폰의 브라우저가 장치 선택 창을 열지 않았어요. Android에서 WebHID는 Android 17 이상의 Chrome 158 이상이 필요하고, 아직 모든 휴대폰에서 되지는 않을 수 있어요(이 휴대폰: Android 17, Chrome 158).",
    );
  });

  it("leaves the versions out when it doesn't know them", () => {
    expect(noDeviceNotice(2, ANDROID_UNKNOWN, "en")).toBe(
      "The browser on this phone did not open its device picker. On Android, WebHID needs Chrome 158 or later on Android 17 or later, and may not work on every phone yet.",
    );
    expect(noDeviceNotice(2, ANDROID_UNKNOWN, "ko")).not.toContain("이 휴대폰:");
  });

  it("doesn't hedge on whether a picker appeared", () => {
    for (const platform of [DESKTOP, ANDROID]) {
      for (const lang of ["en", "ko"] as const) expect(noDeviceNotice(2, platform, lang)).not.toMatch(/If no device picker|뜨지 않았다면/);
    }
  });
});

describe("openFailedNotice", () => {
  it("names the device, without a doubled full stop after the browser's words", () => {
    expect(openFailedNotice("FIIO BTR25", "Failed to open the device.", "en")).toBe(
      "Could not open FIIO BTR25: Failed to open the device. Another tab or app (such as the vendor's web app) may be using it.",
    );
    expect(openFailedNotice("", "Failed to open the device.", "ko")).toBe(
      "장치를 열지 못했어요: Failed to open the device. 다른 탭이나 앱(제조사 웹앱 등)이 쓰고 있을 수 있어요.",
    );
  });
});

describe("connectErrorNotice", () => {
  it("gives the browser's words off Android, as before for the picker", () => {
    expect(connectErrorNotice("requestDevice", "Something failed.", DESKTOP, "en")).toBe(
      "Could not open the device picker: Something failed.",
    );
    expect(connectErrorNotice("getDevices", "Something failed.", DESKTOP, "en")).toBe("Could not connect: Something failed.");
    expect(connectErrorNotice("getDevices", "NotSupportedError", DESKTOP, "ko")).toBe("연결하지 못했어요: NotSupportedError.");
  });

  it("says the same, without the Android words, for an error nothing more is known about", () => {
    expect(connectFailedNotice("Something failed.", "en")).toBe("Could not connect: Something failed.");
    expect(connectFailedNotice("Something failed", "ko")).toBe("연결하지 못했어요: Something failed.");
  });

  it("adds what WebHID needs on Android, whether or not a picker was asked for", () => {
    expect(connectErrorNotice("getDevices", "WebHID is not supported.", ANDROID, "en")).toBe(
      "Could not connect: WebHID is not supported. On Android, WebHID needs Chrome 158 or later on Android 17 or later, and may not work on every phone yet (this phone: Android 17, Chrome 158).",
    );
    expect(connectErrorNotice("requestDevice", "NotSupportedError", ANDROID_UNKNOWN, "ko")).toBe(
      "연결하지 못했어요: NotSupportedError. Android에서 WebHID는 Android 17 이상의 Chrome 158 이상이 필요하고, 아직 모든 휴대폰에서 되지는 않을 수 있어요.",
    );
  });
});
