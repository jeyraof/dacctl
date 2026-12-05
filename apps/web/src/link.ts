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

  async close(): Promise<void> {
    if (this.device.opened) await this.device.close();
  }
}
