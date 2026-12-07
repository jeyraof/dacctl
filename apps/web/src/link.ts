export type InputListener = (reportId: number, data: Uint8Array) => void;

/** Byte-level connection to one HID device. The session never touches WebHID directly. */
export interface HidLink {
  /** Sends one output report. `data` excludes the report id. */
  sendReport(reportId: number, data: Uint8Array<ArrayBuffer>): Promise<void>;
  /**
   * Starts delivering input reports with their report id (0 for unnumbered reports); `data` excludes
   * the id. Returns a function that stops it.
   */
  onInput(listener: InputListener): () => void;
  /**
   * Length in bytes of the device's output report `reportId`, from its report descriptor, or `null` when
   * the descriptor gives none. Requests marked `padToReportSize` are zero-padded to it.
   */
  outputReportLength(reportId: number): number | null;
  /**
   * Reads feature report `reportId` (a HID GET_REPORT request), for requests whose reply is a feature
   * report (`featureReportId`). Returns the data as WebHID's `receiveFeatureReport` does, which for a
   * numbered report may start with the report id. Links of devices that never reply this way leave it out.
   */
  receiveFeatureReport?(reportId: number): Promise<Uint8Array>;
  /**
   * Calls `listener` when the device drops off USB (`false`) and when it is back (`true`), and returns a function
   * that stops it. Simulators only: a real device says so with `navigator.hid`'s `disconnect` and `connect`
   * events. Unlike input reports, this goes on after `close`, so that the same link can be opened again.
   */
  onPresence?(listener: (present: boolean) => void): () => void;
  close(): Promise<void>;
}

export class WebHidLink implements HidLink {
  private constructor(readonly device: HIDDevice) {}

  static async open(device: HIDDevice): Promise<WebHidLink> {
    if (!device.opened) await device.open();
    return new WebHidLink(device);
  }

  sendReport(reportId: number, data: Uint8Array<ArrayBuffer>): Promise<void> {
    return this.device.sendReport(reportId, data);
  }

  onInput(listener: InputListener): () => void {
    const handler = (e: HIDInputReportEvent) =>
      listener(e.reportId, new Uint8Array(e.data.buffer, e.data.byteOffset, e.data.byteLength));
    this.device.addEventListener("inputreport", handler);
    return () => this.device.removeEventListener("inputreport", handler);
  }

  async receiveFeatureReport(reportId: number): Promise<Uint8Array> {
    const view = await this.device.receiveFeatureReport(reportId);
    return new Uint8Array(view.buffer, view.byteOffset, view.byteLength);
  }

  /**
   * The sum of report size × report count over the output items with this report id in every top-level
   * collection, in bytes rounded up; `null` when that is 0. The official FiiO app computes it this way.
   */
  outputReportLength(reportId: number): number | null {
    let bits = 0;
    for (const collection of this.device.collections ?? []) {
      for (const report of collection.outputReports ?? []) {
        if ((report.reportId ?? 0) !== reportId) continue;
        for (const item of report.items ?? []) bits += (item.reportSize ?? 0) * (item.reportCount ?? 0);
      }
    }
    return bits > 0 ? Math.ceil(bits / 8) : null;
  }

  async close(): Promise<void> {
    if (this.device.opened) await this.device.close();
  }
}
