// Run from inside the unpacked package to exercise its public exports.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import {
  initPitfight, listPitfightPool, PitfightError, PitfightMatch, resolvePitfightCard,
} from "managym-pitfight-wasm";
import { samples } from "./example/builds.mjs";

const fails = code => error => error instanceof PitfightError && error.code === code;
assert.throws(listPitfightPool, fails("not_initialized"));
await assert.rejects(initPitfight(new Uint8Array(4)), fails("init_failed"));
const bytes = await readFile(new URL(import.meta.resolve("managym-pitfight-wasm/wasm")));
const catalog = await initPitfight(bytes);
assert.equal(catalog.poolSize, 250);
assert.equal(listPitfightPool().length, catalog.poolSize);

const { stage, builds } = structuredClone(samples.round1);
assert.equal(resolvePitfightCard(builds[0].hand[0].scryfallId).faces[1], "Stomp");
assert.equal(resolvePitfightCard("Stomp"), null);
builds[0].basics = builds[0].basics.map(({ instanceId }) => ({ instanceId, land: "Mountain" }));
const create = seed => PitfightMatch.create({ stage, builds, seed });
for (const seed of [2 ** 53, -1, NaN, 0.5, "0x1", 2n ** 64n]) {
  assert.throws(() => create(seed), fails("invalid_seed"));
}

for (const seed of [7, "9007199254740993", 2n ** 64n - 1n]) {
  const match = create(seed);
  assert.equal(match.result(), null);
  assert.equal(match.viewerState(1).decision, null);
  const digest = match.stateDigest();
  const { decision } = match.viewerState(0);
  const offerId = decision.offers[0].id;
  const command = {
    commandId: "cast", expectedRevision: decision.revision, offerId,
    objectPreconditions: decision.objectCandidates.filter(c => c.offerId === offerId),
  };
  assert.throws(() => match.viewerState(2 ** 32), fails("invalid_seat"));
  assert.throws(() => match.applyCommand(1, command), fails("wrong_seat"));
  assert.throws(() => match.applyCommand(0, {}), fails("malformed_command"));
  assert.throws(() => match.applyCommand(0, { ...command, answers: [1] }), fails("malformed_command"));
  assert.equal(match.stateDigest(), digest);
  const { receipt, viewerState } = match.applyCommand(0, command);
  assert.equal(receipt.afterRevision, match.revision());
  assert.deepEqual(viewerState, match.viewerState(0));
  const replay = match.exportReplayJson();
  assert.equal(JSON.parse(replay, (key, value, context) => key === "seed" ? context.source : value).seed, String(seed));
  assert.throws(() => match.applyCommand(match.currentChooser(), command), fails("stale_revision"));
  const restored = PitfightMatch.fromReplayJson(replay, builds);
  assert.equal(restored.stateDigest(), match.stateDigest());
  assert.deepEqual(restored.viewerState(0), viewerState);
  restored.dispose();
  match.dispose();
  match.dispose();
  assert.throws(() => match.revision(), fails("disposed"));
}

// Follow the package guide from cube printings through replay restore.
const cubeRows = [
  { scryfallId: "f9b2ff2a-6dfe-4635-8da2-22d525e82b94", oracleId: "a9d288b8-cdc1-4e55-a0c9-d6edfc95e65d" }, // Shock
  { scryfallId: "d4f1cc9e-4f99-4c26-ac1b-8ef069fa8ceb", oracleId: "68954295-54e3-4303-a6bc-fc4547a4e3a3" }, // Llanowar Elves
  { scryfallId: "367dbefe-3366-408e-9fcf-7dc00f8cc201", oracleId: "5748ebf1-24e3-499d-ab7c-c2cebd462a24" }, // Giant Growth
  { scryfallId: "f8ac5006-91bd-4803-93da-f87cf196dd2f", oracleId: "4b7ac066-e5c7-43e6-9e7e-2739b24a905d" }, // Serra Angel
  { scryfallId: "11bf83bb-c95b-4b4f-9a56-ce7a1816307a", oracleId: "edd531b9-f615-4399-8c8c-1c5e18c4acbf" }, // Delver of Secrets
  { scryfallId: "958262ec-8e52-40cf-a9fd-a60e42643e15", oracleId: "713332c1-5bd8-400f-bfff-c1ca0697a043" }, // Opt
  { scryfallId: "8512f2c1-6361-4b79-843f-80b6bceeeb99", oracleId: "837182db-1bf3-4a2c-bd01-1af9d9873561" }, // Unsummon
  { scryfallId: "2722d7e2-61c6-4934-9c21-875ee78fd06c", oracleId: "a7e97fa9-4b72-4548-b854-5be5f18a6f1a" }, // Disenchant
  { scryfallId: "00000000-0000-0000-0000-000000000001", oracleId: "00000000-0000-0000-0000-000000000002" }, // unsupported card
];
const printingMap = Object.fromEntries(cubeRows.map(row => [row.scryfallId, row.oracleId]));
const cardPool = cubeRows.map(row => resolvePitfightCard(row.scryfallId, printingMap))
  .filter(card => card?.kind === "pool").map(card => card.oracleId);
assert.equal(cardPool.length, 8);
const custom = structuredClone(samples.round1);
for (const [seat, build] of custom.builds.entries()) {
  [...build.hand, ...build.sideboard].forEach((card, i) => {
    card.scryfallId = cubeRows[seat * 4 + i].scryfallId;
  });
  const lands = seat ? ["Island", "Island", "Island"] : ["Mountain", "Forest", "Forest"];
  build.basics = build.basics.map(({ instanceId }, i) => ({ instanceId, land: lands[i] }));
}
custom.builds[1].upgrades.push({
  instanceId: "s1-u0", kind: "immediate_action", targetScryfallId: cubeRows[4].scryfallId,
  targetFaceIndex: 1, revealed: false,
});
const config = { ...custom, seed: 7n, cardPool, printingMap };
assert.throws(() => PitfightMatch.create({ ...config, cardPool: [cubeRows[0].scryfallId] }), fails("invalid_pool"));
assert.throws(() => PitfightMatch.create({ ...config, cardPool: cardPool.slice(0, -1) }), fails("invalid_build"));
for (const buildVisibility of ["open", "closed"]) {
  const game = PitfightMatch.create({ ...config, buildVisibility });
  const view = game.viewerState(0);
  assert.doesNotMatch(JSON.stringify(view), /s1-h|s1-sb|s1-u|Insectile Aberration/);
  if (buildVisibility === "open") {
    assert.deepEqual(view.buildLists.opponent.sideboard, [{ name: "Disenchant", oracleId: cardPool[7], count: 1 }]);
    assert.deepEqual(view.buildLists.agent, game.viewerState(1).buildLists.opponent);
  } else {
    assert.equal("buildLists" in view, false);
  }
  const replay = game.exportReplayJson();
  assert.throws(() => PitfightMatch.fromReplayJson(replay, custom.builds), fails("invalid_replay"));
  const restored = PitfightMatch.fromReplayJson(replay, custom.builds, printingMap);
  for (const seat of [0, 1]) assert.deepEqual(restored.viewerState(seat), game.viewerState(seat));
  restored.dispose();
  game.dispose();
}
