import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  cpSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync,
} from "node:fs";
import { dirname, join } from "node:path";
import { brotliCompressSync, constants, gzipSync } from "node:zlib";

process.chdir(join(import.meta.dirname, ".."));
const target = "wasm32-unknown-unknown";
const dist = "package/dist";
const wasm = "wasm/managym_pitfight_wasm_bg.wasm";
const staging = "dist/package";
const read = path => readFileSync(path, "utf8");
const sha256 = bytes => createHash("sha256").update(bytes).digest("hex");
const writeJson = (file, data) => writeFileSync(file, JSON.stringify(data, null, 2) + "\n");
const run = (tool, ...args) => execFileSync(tool, args, { stdio: "inherit" });

function notices(packages) {
  const sections = [read("package/THIRD_PARTY_NOTICES.txt")];
  for (const pkg of packages.filter(p => p.source)) {
    sections.push(`${pkg.name} ${pkg.version} (${pkg.license})`);
    const dir = dirname(pkg.manifest_path);
    for (const file of readdirSync(dir, { withFileTypes: true })) {
      if (file.isFile() && /^(licen[sc]e|notice|copyright)/i.test(file.name)) {
        sections.push(read(join(dir, file.name)));
      }
    }
  }
  return sections.join("\n");
}

function compile(targetDir) {
  rmSync(dist, { recursive: true, force: true });
  run("cargo", "build", "--locked", "--lib", "--target", target, "--release");
  run("wasm-bindgen", "--target", "web", "--out-dir", dist + "/wasm",
    join(targetDir, target, "release/managym_pitfight_wasm.wasm"));
  // --all-features enables experimental encodings browsers cannot load.
  run("node_modules/.bin/wasm-opt", "-Oz",
    ...["bulk-memory", "sign-ext", "mutable-globals", "nontrapping-float-to-int", "reference-types", "multivalue"]
      .map(feature => `--enable-${feature}`),
    join(dist, wasm), "-o", join(dist, wasm));
}

export async function pack(metadata) {
  run("node_modules/.bin/tsc", "-p", "package");
  const { version } = metadata.packages.find(pkg => pkg.name === "managym");
  const pkg = JSON.parse(read("package/package.json"));
  rmSync(staging, { recursive: true, force: true });
  mkdirSync(staging, { recursive: true });
  writeJson(staging + "/package.json", { ...pkg, version });
  cpSync(dist, staging + "/dist", { recursive: true });
  cpSync("example", staging + "/example", { recursive: true });
  cpSync("README.md", staging + "/README.md");
  cpSync("../LICENSE", staging + "/LICENSE");
  writeFileSync(staging + "/THIRD_PARTY_NOTICES.txt", notices(metadata.packages));

  const bytes = readFileSync(join(dist, wasm));
  const api = await import("../package/dist/index.js");
  const catalog = await api.initPitfight(bytes);
  const manifest = {
    name: pkg.name, version, ...catalog,
    poolSha256: sha256(JSON.stringify(api.listPitfightPool())),
    wasmSha256: sha256(bytes),
    wasmBytes: bytes.length,
    gzipBytes: gzipSync(bytes, { level: 9 }).length,
    brotliBytes: brotliCompressSync(bytes, {
      params: { [constants.BROTLI_PARAM_QUALITY]: 5 },
    }).length,
  };
  writeJson(staging + "/manifest.json", manifest);
  const [{ filename, size }] = JSON.parse(execFileSync("npm",
    ["pack", "--ignore-scripts", "--json", "--pack-destination", ".."], { cwd: staging }));
  const checksum = sha256(readFileSync(join("dist", filename))) + "  " + filename;
  writeFileSync("dist/SHA256SUMS.txt", checksum + "\n");
  console.log(manifest, { archiveBytes: size }, checksum);
}

if (import.meta.main) {
  const metadata = JSON.parse(execFileSync("cargo", [
    "metadata", "--locked", "--format-version", "1", "--filter-platform", target,
  ], { maxBuffer: 16 << 20 }));
  compile(metadata.target_directory);
  await pack(metadata);
}
