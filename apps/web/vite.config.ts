import { defineConfig } from "vitest/config";

export default defineConfig({
  // The site lives at its domain's root, and its pages at nested addresses (/fiio/btr25/, 404.html at any
  // address), so assets are linked from the root.
  base: "/",
  build: {
    target: "es2022",
    // scripts/prerender.ts reads where each product photo went (and removes the manifest after).
    manifest: true,
    // Product photos stay files, even small ones: the pages link them as their preview image (og:image).
    assetsInlineLimit: (file) => (file.includes("/assets/devices/") ? false : undefined),
  },
  test: { environment: "node" },
});
