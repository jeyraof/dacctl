import { describe, expect, it } from "vitest";
import {
  chosenLine,
  connectErrorNotice,
  connectFailedNotice,
  count,
  deviceText,
  errorText,
  hex4,
  noDeviceNotice,
  openFailedNotice,
} from "../src/connect-text.ts";
import type { Platform } from "../src/platform.ts";

const ANDROID: Platform = {
  source: "userAgentData",
  android: true,
  browser: { name: "Google Chrome", version: "158.0.7400.50" },
  os: "Android",
  osVersion: "16.0.0",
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

  it("describe a device by product string and USB ids", () => {
    expect(deviceText(BTR25)).toBe('"FIIO BTR25" (VID 0x2972, PID 0x0095)');
    expect(deviceText({ productName: "", vendorId: 1, productId: 2 })).toBe("unnamed device (VID 0x0001, PID 0x0002)");
  });

  it("say what the picker returned", () => {
    expect(chosenLine([])).toBe("requestDevice: no device chosen");
    expect(chosenLine([BTR25])).toBe('requestDevice: 1 device chosen: "FIIO BTR25" (VID 0x2972, PID 0x0095)');
    expect(chosenLine([BTR25, BTR25])).toMatch(/^requestDevice: 2 devices chosen: "FIIO BTR25" .*, "FIIO BTR25" /);
  });
});

describe("noDeviceNotice", () => {
  it("is nothing off Android: closing the picker is the user's choice", () => {
    expect(noDeviceNotice(DESKTOP, "en")).toBeNull();
    expect(noDeviceNotice(DESKTOP, "ko")).toBeNull();
  });

  it("tells Android what WebHID needs, with the phone's versions", () => {
    expect(noDeviceNotice(ANDROID, "en")).toBe(
      "No device was chosen. If no device picker appeared, WebHID may not work on this phone: it needs Android 17 or later and Chrome 158 or later (this phone: Android 16, Chrome 158).",
    );
    expect(noDeviceNotice(ANDROID, "ko")).toBe(
      "고른 장치가 없어요. 장치 선택 창이 뜨지 않았다면 이 휴대폰에서는 WebHID가 동작하지 않을 수 있어요. Android 17 이상과 Chrome 158 이상이 필요해요(이 휴대폰: Android 16, Chrome 158).",
    );
  });

  it("leaves the versions out when it doesn't know them", () => {
    expect(noDeviceNotice(ANDROID_UNKNOWN, "en")).toBe(
      "No device was chosen. If no device picker appeared, WebHID may not work on this phone: it needs Android 17 or later and Chrome 158 or later.",
    );
    expect(noDeviceNotice(ANDROID_UNKNOWN, "ko")).not.toContain("이 휴대폰:");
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

  it("adds what WebHID needs on Android", () => {
    expect(connectErrorNotice("getDevices", "WebHID is not supported.", ANDROID, "en")).toBe(
      "Could not connect: WebHID is not supported. If no device picker appeared, WebHID may not work on this phone: it needs Android 17 or later and Chrome 158 or later (this phone: Android 16, Chrome 158).",
    );
    expect(connectErrorNotice("requestDevice", "NotSupportedError", ANDROID_UNKNOWN, "ko")).toBe(
      "연결하지 못했어요: NotSupportedError. 장치 선택 창이 뜨지 않았다면 이 휴대폰에서는 WebHID가 동작하지 않을 수 있어요. Android 17 이상과 Chrome 158 이상이 필요해요.",
    );
  });
});
