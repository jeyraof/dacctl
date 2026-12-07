import { describe, expect, it } from "vitest";
import { reasonSentence, sampleRateText, segmentedFit, sharedReason } from "../src/controls.ts";

/** A setting card's horizontal padding and border (style.css `.setting`: 18 px and 1 px a side). */
const INSET = 38;

/** The settings grid of a device page in a 1280 px window: three columns (Chrome's `grid-template-columns`). */
const THREE = { tracks: "301.333px 301.333px 301.333px", width: 928, gap: 12 };

/** A wider window: five columns. */
const FIVE = { tracks: "301px 301px 301px 301px 301px", width: 1553, gap: 12 };

/** The grid in a 390 px window: one column. */
const ONE = { tracks: "358px", width: 358, gap: 12 };

// Button widths on one line as Chrome lays them out in the simulators (`?demo=`), frame included.
describe("segmentedFit", () => {
  it("leaves buttons that fit their card where they are", () => {
    expect(segmentedFit(111, THREE, INSET)).toBe(1); // UA6 Gain: Low | High
    expect(segmentedFit(263.333, THREE, INSET)).toBe(1); // exactly a column's content box
    expect(segmentedFit(263.8, THREE, INSET)).toBe(1); // sub-pixel layout
    expect(segmentedFit(320, ONE, INSET)).toBe(1);
  });

  it("spans the fewest columns that hold the buttons", () => {
    expect(segmentedFit(301, THREE, INSET)).toBe(2); // UA6 Background Theme: Default | Far Peak | Inked | Shadow
    expect(segmentedFit(275, THREE, INSET)).toBe(2); // DX1 II Auto Screen-off Time: 5 s | … | Never
    expect(segmentedFit(265, THREE, INSET)).toBe(2); // Elite DSD Filter, two pixels over
    expect(segmentedFit(338, FIVE, INSET)).toBe(2); // UA6 화면 회전 in Korean
    expect(segmentedFit(600, FIVE, INSET)).toBe(3);
  });

  it("gives buttons that need every column the whole row", () => {
    expect(segmentedFit(578, THREE, INSET)).toBe("row");
    expect(segmentedFit(890, THREE, INSET)).toBe("row");
  });

  it("wraps buttons too wide for the whole row", () => {
    expect(segmentedFit(891, THREE, INSET)).toBe("wrap");
    expect(segmentedFit(338, ONE, INSET)).toBe("wrap"); // UA6 화면 회전 in Korean on a phone
  });

  it("counts the columns that auto-fit left empty", () => {
    // Two cards in three columns: Chrome widens them and reports the empty column as 0px. A wider card would
    // fill it and narrow the other card to one column, so a column counts as a third of the grid either way.
    const twoCards = { tracks: "458px 458px 0px", width: 928, gap: 12 };
    expect(segmentedFit(263, twoCards, INSET)).toBe(1);
    expect(segmentedFit(300, twoCards, INSET)).toBe(2);
  });

  it("treats anything but a laid-out grid as one column", () => {
    expect(segmentedFit(300, { tracks: "none", width: 400, gap: 0 }, INSET)).toBe(1);
    expect(segmentedFit(380, { tracks: "none", width: 400, gap: 0 }, INSET)).toBe("wrap");
  });
});

describe("sampleRateText", () => {
  it("shows a sample rate as the official TOPPING app does, DSD above 768 kHz", () => {
    expect([0, 44_100, 48_000, 192_000, 768_000, 2_822_400, 11_289_600].map(sampleRateText)).toEqual([
      "—",
      "PCM 44.1 kHz",
      "PCM 48.0 kHz",
      "PCM 192.0 kHz",
      "PCM 768.0 kHz",
      "DSD 2.82 MHz",
      "DSD 11.28 MHz",
    ]);
  });
});

describe("sharedReason", () => {
  const STANDBY = "the DX1 II is in standby; power it on first";
  const HP_OFF = "Gain cannot be changed while HP output is off";

  it("is the reason that locks at least half of the controls", () => {
    // Standby: everything but the power switch.
    expect(sharedReason([undefined, STANDBY, STANDBY, STANDBY])).toBe(STANDBY);
    expect(sharedReason([STANDBY, STANDBY, undefined, undefined])).toBe(STANDBY);
    // The most common one when two lock half each.
    expect(sharedReason([STANDBY, STANDBY, STANDBY, HP_OFF, HP_OFF, undefined])).toBe(STANDBY);
  });

  it("leaves reasons of one or a few controls to their cards", () => {
    expect(sharedReason([undefined, HP_OFF, undefined, undefined])).toBeUndefined();
    expect(sharedReason([HP_OFF, STANDBY, undefined])).toBeUndefined();
    // One control of two is not "most".
    expect(sharedReason([HP_OFF, undefined])).toBeUndefined();
    expect(sharedReason([undefined, undefined])).toBeUndefined();
    expect(sharedReason([])).toBeUndefined();
  });
});

describe("reasonSentence", () => {
  it("capitalizes a reason and ends it with a full stop", () => {
    expect(reasonSentence("the DX1 II is in standby; power it on first")).toBe("The DX1 II is in standby; power it on first.");
    expect(reasonSentence("Gain cannot be changed while HP output is off.")).toBe("Gain cannot be changed while HP output is off.");
    expect(reasonSentence("DX1 II가 대기 중이에요. 먼저 전원을 켜 주세요")).toBe("DX1 II가 대기 중이에요. 먼저 전원을 켜 주세요.");
    expect(reasonSentence("Reconnecting…")).toBe("Reconnecting…");
  });
});
