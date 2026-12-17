// Run against the exact archive served from a temporary directory.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { once } from "node:events";
import { copyFile, mkdtemp, readFile, rm } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { extname, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";
import { chromium } from "playwright-core";

const { values: { archive } } = parseArgs({ options: { archive: { type: "string" } } });
assert(archive, "Pass --archive <package.tgz>");

function trace(scenario, seed) {
  const stdout = execFileSync("cargo", [
    "run", "--quiet", "--locked", "--bin", "pitfight_golden", "--", scenario, seed,
  ], { cwd: join(import.meta.dirname, ".."), encoding: "utf8", maxBuffer: 64 << 20 });
  return stdout.trim().split("\n").map(line => JSON.parse(line));
}

function instance([seat, section, index], builds) {
  const key = { basic: "basics", upgrade: "upgrades", hand: "hand", sideboard: "sideboard" }[section];
  const { instanceId, scryfallId } = builds[seat][key][index];
  return { seat, section, index, instanceId, scryfallId };
}

function compareView(view, native, builds) {
  const { slots, decision, ...rest } = native;
  const visibleInstances = Object.fromEntries(Object.entries(slots).map(([id, slot]) => [id, instance(slot, builds)]));
  let expected = null;
  if (decision) {
    const { schema_version, object_candidates, ...frame } = decision;
    expected = { ...frame, schemaVersion: schema_version, objectCandidates: object_candidates.map(c => ({
      offerId: c.offer_id, role: c.role, candidateId: c.candidate_id, decisionFingerprint: c.decision_fingerprint,
    })) };
  }
  assert.deepEqual(view, { ...rest, visibleInstances, decision: expected });
}

async function play(page, scenario, seed, samples) {
  const rows = trace(scenario, seed);
  const { builds, buildVisibility } = samples[scenario];
  const { createMs, privateView } = await page.evaluate(async config => {
    const { PitfightMatch, PitfightError } = await import("/dist/index.js");
    function rejects(code, fn) {
      try { fn(); }
      catch (error) {
        if (error instanceof PitfightError && error.code === code && error.message === "Pitfight: " + code) return;
        throw error;
      }
      throw Error("Expected " + code);
    }
    const start = performance.now();
    const game = PitfightMatch.create(config);
    const createMs = performance.now() - start;
    window.game = game;
    window.config = config;
    rejects("invalid_pool", () => PitfightMatch.create({ ...config, cardPool: [] }));
    rejects("invalid_seed", () => PitfightMatch.create({ ...config, seed: 2 ** 53 }));
    for (const scryfallId of ["Lightning Bolt", "00000000-0000-0000-0000-000000000001"]) {
      const bad = structuredClone(config);
      bad.builds[0].hand[0].scryfallId = scryfallId;
      rejects("unmapped_scryfall_id", () => PitfightMatch.create(bad));
    }
    const bad = structuredClone(config);
    bad.builds[0].hand[0].instanceId = bad.builds[1].hand[0].instanceId;
    rejects("duplicate_instance_id", () => PitfightMatch.create(bad));
    const view = game.viewerState(0);
    const command = { commandId: "test", expectedRevision: view.revision, offerId: view.decision.offers[0].id, objectPreconditions: [] };
    const digest = game.stateDigest();
    for (const [code, seat, input] of [
      ["wrong_seat", 1, command], ["malformed_command", 0, {}],
      ["unknown_offer", 0, { ...command, offerId: 999 }],
      ["stale_revision", 0, { ...command, expectedRevision: view.revision - 1 }],
      ["illegal_command", 0, { ...command, objectPreconditions: [
        { decisionFingerprint: "bad", offerId: command.offerId, role: 0, candidateId: 1 },
      ] }],
    ]) {
      rejects(code, () => game.applyCommand(seat, input));
      if (game.stateDigest() !== digest || game.revision() !== view.revision) throw Error(code + " mutated match");
    }
    return { createMs, privateView: JSON.stringify(view) };
  }, { ...samples[scenario], seed });
  assert.doesNotMatch(privateView, /s1-h|s1-sb|s1-u|Insectile Aberration/);
  if (buildVisibility === "open") {
    assert.match(privateView, /Delver of Secrets/);
  } else {
    assert.doesNotMatch(privateView, /Great Sable Stag|Mantis Rider|buildLists/);
  }
  const timings = [];
  const zones = [new Set(), new Set()];
  for (const row of rows) {
    const actual = await page.evaluate(async command => {
      const { game } = window;
      const digest = game.stateDigest();
      const start = performance.now();
      const views = [game.viewerState(0), game.viewerState(1)];
      const result = game.result();
      if (command) {
        const seat = game.currentChooser();
        command.objectPreconditions = views[seat].decision.objectCandidates.filter(c => c.offerId === command.offerId);
        game.applyCommand(seat, command);
      }
      const elapsed = performance.now() - start;
      const replay = game.exportReplayJson();
      const { PitfightMatch } = await import("/dist/index.js");
      const restored = PitfightMatch.fromReplayJson(replay, window.config.builds, window.config.printingMap);
      for (const seat of [0, 1]) {
        if (JSON.stringify(restored.viewerState(seat)) !== JSON.stringify(game.viewerState(seat))) {
          throw Error("Restored projection diverged for seat " + seat);
        }
      }
      restored.dispose();
      if (!command) game.dispose();
      return { digest, views, elapsed, result, replay: command ? null : replay };
    }, row.command ?? null);
    assert.equal(actual.digest, row.digest);
    for (const [seat, view] of actual.views.entries()) {
      compareView(view, row.views[seat], builds);
      const { board, visibleInstances } = view;
      const rider = id => visibleInstances[id]?.instanceId === "s1-h0";
      for (const c of [...board.agent_cards, ...board.opponent_cards]) {
        if (rider(c.id)) zones[seat].add(c.zone);
      }
      if ([...board.agent_permanents, ...board.opponent_permanents].some(p => rider(p.id))) zones[seat].add(2);
    }
    if (row.command) {
      assert.equal(actual.result, null);
      timings.push(actual.elapsed);
    } else {
      assert.equal(actual.replay, row.replay);
      const expected = row.result;
      expected.revealedUpgrades = expected.revealedUpgrades.map((list, seat) =>
        list.map(([index, kind, chosenName]) => ({
          ...instance([seat, "upgrade", index], builds), kind, chosenName,
        })));
      assert.deepEqual(actual.result, expected);
    }
  }
  if (scenario === "round1" && seed === "7") {
    assert(zones[1].has(1) && !zones[0].has(1));
    for (const seen of zones) assert(seen.has(2) && seen.has(3), "Mantis Rider missing after cast or death");
  }
  timings.sort((a, b) => a - b);
  console.log({ scenario, seed, createMs, steps: timings.length,
    meanMs: timings.reduce((a, b) => a + b) / timings.length, p95Ms: timings[Math.ceil(timings.length * .95) - 1] });
}

async function smoke(page, origin, samples) {
  await page.goto(origin + "/README.md");
  const initMs = await page.evaluate(async () => {
    const { initPitfight } = await import("/dist/index.js");
    for (const source of ["/missing.wasm", new Uint8Array(4)]) {
      try { await initPitfight(source); throw Error("Accepted broken asset"); }
      catch (error) { if (error.code !== "init_failed") throw error; }
    }
    const start = performance.now();
    await initPitfight();
    return performance.now() - start;
  });
  console.log({ initMs });
  const custom = structuredClone(samples.carryover);
  const delver = "11bf83bb-c95b-4b4f-9a56-ce7a1816307a";
  custom.builds[1].sideboard[0].scryfallId = delver;
  Object.assign(custom.builds[1].upgrades[0], { targetScryfallId: delver, targetFaceIndex: 1 });
  custom.printingMap = { [delver]: "edd531b9-f615-4399-8c8c-1c5e18c4acbf" };
  custom.cardPool = ["Bonecrusher Giant", "Lightning Bolt", "Captain Lannery Storm", "Boros Charm",
    "Goldspan Dragon", "Great Sable Stag", "Kitchen Finks", "Pugnacious Hammerskull",
    "Prosperous Innkeeper", "Delver of Secrets"];
  custom.buildVisibility = "open";
  samples = { ...samples, custom };
  for (const [scenario, seed] of [["round1", "7"], ["carryover", "7"], ["custom", "7"],
    ["round1", "9007199254740993"], ["carryover", "18446744073709551615"]]) {
    await play(page, scenario, seed, samples);
  }
  await page.goto(origin + "/example/index.html");
  await page.locator("#choices button").first().waitFor();
  const initial = await page.locator("#status").innerText();
  await page.selectOption("#seat", "1");
  assert.equal(await page.locator("#choices button").count(), 0);
  await page.selectOption("#seat", "0");
  await page.locator("#choices button").first().click();
  const after = await page.locator("#status").innerText();
  assert.notEqual(after, initial);
  await page.getByText("Private replay", { exact: true }).click();
  await page.click("#save");
  await page.click("#start");
  assert.equal(await page.locator("#status").innerText(), initial);
  await page.click("#restore");
  assert.equal(await page.locator("#status").innerText(), after);
  await page.selectOption("#sample", "carryover");
  await page.click("#start");
  assert.match(await page.locator("#hand").innerText(), /Goldspan Dragon/);
  assert.equal(await page.locator("#error").innerText(), "");
}

const temp = await mkdtemp(join(tmpdir(), "pitfight-"));
const root = join(temp, "package");
const mime = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript",
  ".wasm": "application/wasm", ".md": "text/plain" };
const server = createServer(async (req, res) => {
  const path = new URL(req.url, "http://localhost").pathname;
  try {
    const data = await readFile(join(root, path));
    res.writeHead(200, { "Content-Type": mime[extname(path)] }).end(data);
  } catch { res.writeHead(404).end(); }
});
let browser;
try {
  execFileSync("tar", ["-xzf", resolve(archive), "-C", temp]);
  await copyFile(join(import.meta.dirname, "node_test.mjs"), join(root, "node_test.mjs"));
  execFileSync(process.execPath, ["node_test.mjs"], { cwd: root, stdio: "inherit" });
  const { samples } = await import(pathToFileURL(join(root, "example/builds.mjs")));
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  const origin = "http://127.0.0.1:" + server.address().port;
  browser = await chromium.launch();
  const page = await browser.newPage({ serviceWorkers: "block" });
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  await page.route("**/*", route => {
    const url = route.request().url();
    if (new URL(url).origin === origin) return route.continue();
    errors.push(url);
    return route.abort();
  });
  await smoke(page, origin, samples);
  assert.deepEqual(errors, []);
} finally {
  await browser?.close();
  server.close();
  await rm(temp, { recursive: true, force: true });
}
