// Run from inside the unpacked package to exercise its public exports.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import {
  initPitfight, listPitfightPool, PitfightError, PitfightMatch, resolvePitfightCard,
} from "managym-pitfight-wasm";

const fails = code => error => error instanceof PitfightError && error.code === code;
assert.throws(listPitfightPool, fails("not_initialized"));
await assert.rejects(initPitfight(new Uint8Array(4)), fails("init_failed"));
const bytes = await readFile(new URL(import.meta.resolve("managym-pitfight-wasm/wasm")));
const catalog = await initPitfight(bytes);
assert.equal(catalog.poolSize, 250);
assert.equal(listPitfightPool().length, catalog.poolSize);

const hand = [
  "09fd2d9c-1793-4beb-a3fb-7a869f660cd4",
  "d573ef03-4730-45aa-93dd-e45ac1dbaf4a",
  "5ab86a8a-7a0a-473e-9a97-da2fe0ab866c",
];
assert.equal(resolvePitfightCard(hand[0]).faces[1], "Stomp");
assert.equal(resolvePitfightCard("Stomp"), null);
const builds = [0, 1].map(seat => ({
  hand: hand.map((scryfallId, i) => ({ instanceId: `${seat}-h${i}`, scryfallId })),
  basics: [0, 1, 2].map(i => ({ instanceId: `${seat}-b${i}`, land: "Mountain" })),
  upgrades: [], treasures: 0, poison: 0, sideboard: [],
}));
const create = seed => PitfightMatch.create({ stage: 3, builds, seed });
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
