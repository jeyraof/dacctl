import { readFileSync } from "node:fs";
import { initSync } from "../wasm/dacctl_wasm.js";

/** Loads the built wasm core. Call from `beforeAll`. */
export function initWasm(): void {
  initSync({ module: readFileSync(new URL("../wasm/dacctl_wasm_bg.wasm", import.meta.url)) });
}
