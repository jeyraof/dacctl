import type { Simulators } from "./index.ts";
import { MockWalkplayLink } from "./walkplay.ts";

/** NiceHCK simulators, by model id. NiceHCK devices speak WalkPlay HID (`walkplay.ts`). */
export const SIMULATORS: Simulators = {
  "nicehck.octave": { alias: "octave", create: () => new MockWalkplayLink() },
};
