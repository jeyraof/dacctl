/**
 * The last step of `pnpm build`: writes the static site into dist/ (src/static-site.ts): every page in both
 * languages as its own HTML file, 404.html, sitemap.xml and robots.txt, from the built index.html.
 *
 * Runs in Node without network or browser. The app's modules are loaded through Vite (in-process, no
 * server listening), which compiles them as for the browser; the wasm core is loaded from wasm/, which
 * `pnpm wasm` built. Product photos get the addresses the build gave them (its manifest).
 */
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

const root = fileURLToPath(new URL("..", import.meta.url));
const dist = join(root, "dist");

/** The date of the last commit, the sitemap's `lastmod`; today without git. */
function lastmod(): string {
  try {
    const date = execFileSync("git", ["log", "-1", "--format=%cs"], { cwd: root, encoding: "utf8" }).trim();
    if (/^\d{4}-\d{2}-\d{2}$/.test(date)) return date;
  } catch {
    // Not a git checkout.
  }
  return new Date().toISOString().slice(0, 10);
}

const manifest = JSON.parse(readFileSync(join(dist, ".vite/manifest.json"), "utf8")) as Record<string, { file: string }>;

const server = await createServer({
  root,
  logLevel: "warn",
  appType: "custom",
  server: { middlewareMode: true, hmr: false, ws: false, watch: null },
});
try {
  const wasm = await server.ssrLoadModule("/wasm/dacctl_wasm.js");
  wasm.initSync({ module: readFileSync(join(root, "wasm/dacctl_wasm_bg.wasm")) });
  const { createSite } = await server.ssrLoadModule("/src/routes.ts");
  const { deviceImage } = await server.ssrLoadModule("/src/devices.ts");
  const { demoName } = await server.ssrLoadModule("/src/mocks/index.ts");
  const { generateSite } = await server.ssrLoadModule("/src/static-site.ts");

  /** A photo's address in the build, from its source address (`/src/assets/…`) as `deviceImage` gives it. */
  const image = (modelId: string): string | undefined => {
    const source: string | undefined = deviceImage(modelId);
    if (source === undefined) return undefined;
    const built = manifest[source.replace(/^\//, "")];
    if (!built) throw new Error(`the build has no ${source}`);
    return `/${built.file}`;
  };

  const files: { path: string; content: string }[] = generateSite({
    template: readFileSync(join(dist, "index.html"), "utf8"),
    site: createSite(wasm.models(), wasm.unsupportedModels()),
    image,
    demo: demoName,
    lastmod: lastmod(),
  });
  for (const file of files) {
    const target = join(dist, file.path);
    mkdirSync(dirname(target), { recursive: true });
    writeFileSync(target, file.content);
  }
  rmSync(join(dist, ".vite"), { recursive: true, force: true });
  const pages = files.filter((f) => f.path.endsWith("index.html")).length;
  console.log(`prerender: ${pages} pages, 404.html, sitemap.xml and robots.txt in dist/`);
} finally {
  await server.close();
}
