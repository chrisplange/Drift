// Packs the built web app. Trunk runs this after a release build (see Trunk.toml): the app's
// `.wasm` becomes a `.wasm.gz`, and the page unpacks it as it comes in (`unpacked` in
// index.html). Cloudflare Pages, which serves the site, takes no file over 25 MiB, and the app
// packs to about 40% of its size.
import { createHash } from "node:crypto";
import { readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { gzipSync } from "node:zlib";

if (process.env.TRUNK_PROFILE !== "release") process.exit(0);

/** `text` with the one place `from` matches replaced, or no build. */
function replaceOne(text, from, to) {
  const found = [...text.matchAll(new RegExp(from, "g"))].length;
  if (found !== 1) {
    throw new Error(`pack.mjs: ${found} matches of ${from} in index.html, not 1 (has Trunk changed?)`);
  }
  return text.replace(from, to);
}

const dir = process.env.TRUNK_STAGING_DIR;
const apps = readdirSync(dir).filter((name) => name.endsWith(".wasm"));
if (apps.length !== 1) throw new Error(`pack.mjs: ${apps.length} .wasm files in ${dir}, not 1`);
const [app] = apps;

const packed = gzipSync(readFileSync(join(dir, app)), { level: 9 });
writeFileSync(join(dir, `${app}.gz`), packed);
rmSync(join(dir, app));

const page = join(dir, "index.html");
const name = app.replaceAll(".", "\\.");
let html = readFileSync(page, "utf8");
// Where the app is started: from what comes in, unpacked.
html = replaceOne(
  html,
  new RegExp(`module_or_path: '([^']*${name})'`),
  "module_or_path: await unpacked('$1.gz')",
);
// The link that asks for it early.
html = replaceOne(
  html,
  new RegExp(`(<link rel="preload" href="[^"]*${name})("[^>]*integrity=")[^"]*("[^>]*type=")application/wasm"`),
  `$1.gz$2sha384-${createHash("sha384").update(packed).digest("base64")}$3application/gzip"`,
);
writeFileSync(page, html);
console.log(`Packed ${app}: ${packed.length >> 10} KiB`);
