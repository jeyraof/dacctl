import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ExpectedReconnect, OPEN_RETRY_MS, type ReconnectHooks, sameHidDevice } from "../src/reconnect.ts";

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

interface FakeDevice {
  vendorId: number;
  productId: number;
  productName: string;
}

const DX1: FakeDevice = { vendorId: 0x152a, productId: 0x8750, productName: "DX1 II" };

/** A watch over `DX1` (3 s for the drop, 30 s to come back) whose hooks record what happened. */
function watch(open: (device: FakeDevice) => Promise<void> = async () => undefined) {
  const events: string[] = [];
  const hooks: ReconnectHooks<FakeDevice> = {
    same: sameHidDevice,
    dropped: () => events.push("dropped"),
    open: (device) => {
      events.push(`open ${device.productName}`);
      return open(device);
    },
    back: () => events.push("back"),
    failed: () => events.push("failed"),
    log: () => undefined,
  };
  return { events, reconnect: new ExpectedReconnect<FakeDevice>(DX1, { watchMs: 3_000, timeoutMs: 30_000 }, hooks) };
}

describe("ExpectedReconnect", () => {
  it("takes a drop within the watch, then opens the same device when it is back", async () => {
    const { events, reconnect } = watch();
    await vi.advanceTimersByTimeAsync(40);
    // Another device going away is not the one followed.
    expect(reconnect.disconnected({ ...DX1, productName: "E50 II" })).toBe(false);
    expect(reconnect.disconnected({ ...DX1 })).toBe(true);
    expect([events, reconnect.waiting]).toEqual([["dropped"], true]);
    // Back as a new object (a re-enumeration): opened after the first retry delay.
    await vi.advanceTimersByTimeAsync(3_000);
    expect(reconnect.connected({ ...DX1, productId: 0x8751 })).toBe(false);
    expect(reconnect.connected({ ...DX1 })).toBe(true);
    await vi.advanceTimersByTimeAsync(OPEN_RETRY_MS[0] - 1);
    expect(events).toEqual(["dropped"]);
    await vi.advanceTimersByTimeAsync(1);
    expect(events).toEqual(["dropped", "open DX1 II", "back"]);
    expect(reconnect.active).toBe(false);
    // Nothing more after that, not even the time limit.
    await vi.advanceTimersByTimeAsync(60_000);
    expect(events).toEqual(["dropped", "open DX1 II", "back"]);
  });

  it("tries to open it again at the official delays while it cannot be opened yet", async () => {
    let tries = 0;
    const { events, reconnect } = watch(async () => {
      if (++tries < 3) throw new Error("not ready");
    });
    reconnect.disconnected(DX1);
    reconnect.connected(DX1);
    // A second connect event while it is being opened does not start another round.
    expect(reconnect.connected(DX1)).toBe(true);
    await vi.advanceTimersByTimeAsync(OPEN_RETRY_MS[2]);
    expect(events).toEqual(["dropped", "open DX1 II", "open DX1 II", "open DX1 II", "back"]);
  });

  it("is over without a drop within the watch: a later disconnect is a real one", async () => {
    const { events, reconnect } = watch();
    await vi.advanceTimersByTimeAsync(3_001);
    expect(reconnect.active).toBe(false);
    expect(reconnect.disconnected(DX1)).toBe(false);
    expect(events).toEqual([]);
  });

  it("gives up when the device does not come back in time", async () => {
    const { events, reconnect } = watch(async () => {
      throw new Error("not ready");
    });
    reconnect.disconnected(DX1);
    await vi.advanceTimersByTimeAsync(10_000);
    // Back, but it never opens: it waits for another connect event until the time limit.
    reconnect.connected(DX1);
    await vi.advanceTimersByTimeAsync(OPEN_RETRY_MS.at(-1)!);
    expect(events.filter((e) => e.startsWith("open"))).toHaveLength(OPEN_RETRY_MS.length);
    expect(reconnect.waiting).toBe(true);
    await vi.advanceTimersByTimeAsync(30_000);
    expect(events.at(-1)).toBe("failed");
    expect(reconnect.active).toBe(false);
    expect(reconnect.connected(DX1)).toBe(false);
  });

  it("stops following the device when cancelled", async () => {
    const { events, reconnect } = watch();
    reconnect.cancel();
    expect(reconnect.disconnected(DX1)).toBe(false);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(events).toEqual([]);
  });
});
