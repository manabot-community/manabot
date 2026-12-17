# `managym-pitfight-wasm`

Standalone WebAssembly and TypeScript bindings for 1v1 Pitfight (`managym::pitfight`), with no Python, Academy, training stack, or backend server dependencies.

- Runs the exact same Rust rules engine, default 250-card Crucible pool (or a host-supplied pool from Managym's supported catalog), `"closed"` or `"open"` build visibility, hidden-information privacy, and `managym-snapshot-v1` replay format as native `managym`.
- Ships as one self-contained npm-compatible archive (`managym-pitfight-wasm-0.4.0.tgz`) that works in Vite/TypeScript apps, plain static HTTP pages (`package/example/index.html`), and Node.js / Worker hosts.

## Quick start

Download and unzip the **pitfight-wasm-package** artifact from the Pitfight WASM workflow run. Verify the [checksum](#obtaining-and-verifying-the-archive) before installing in a TypeScript project.

```bash
npm install ./managym-pitfight-wasm-0.4.0.tgz
```

Or unpack it directly for static HTTP hosting (no bundler or Rust required):

```bash
tar -xzf managym-pitfight-wasm-0.4.0.tgz
# Open http://127.0.0.1:8000/example/index.html and choose an offer.
uv run --no-project python -m http.server 8000 --bind 127.0.0.1 --directory package
```

The demo lets you inspect both hands. Use it only for trusted local play. See [online play](#trusted-local--puppet-demo-vs-competitive-online-multiplayer) before connecting players.

This browser example plays Round 1 by choosing the first legal offer at each decision. The interactive version in `example/app.mjs` binds each button to the decision that rendered it.

```ts
import {
  initPitfight,
  PitfightMatch,
  type SeatBuild,
} from "managym-pitfight-wasm";

// 1. Initialize once per runtime (resolves ./wasm/managym_pitfight_wasm_bg.wasm by default)
const catalog = await initPitfight();
console.log(`pool=${catalog.poolSize} printings=${catalog.printingCount}`);

// 2. Submit two builds in play order (seat 0 goes first), using Scryfall printing UUIDs
const builds: [SeatBuild, SeatBuild] = [
  {
    hand: [
      { instanceId: "s0-h0", scryfallId: "09fd2d9c-1793-4beb-a3fb-7a869f660cd4" }, // Bonecrusher Giant
      { instanceId: "s0-h1", scryfallId: "d573ef03-4730-45aa-93dd-e45ac1dbaf4a" }, // Lightning Bolt
      { instanceId: "s0-h2", scryfallId: "5ab86a8a-7a0a-473e-9a97-da2fe0ab866c" }, // Captain Lannery Storm
    ],
    basics: [
      { instanceId: "s0-b0", scryfallId: "eace2c85-976c-425e-9800-5a6ccbd91b56" }, // Mountain
      { instanceId: "s0-b1", scryfallId: "eace2c85-976c-425e-9800-5a6ccbd91b56" }, // Mountain
      { instanceId: "s0-b2", scryfallId: "eace2c85-976c-425e-9800-5a6ccbd91b56" }, // Mountain
    ],
    sideboard: [
      { instanceId: "s0-sb0", scryfallId: "d4ddf9cc-40a7-4b4f-bb51-b08171453c9a" }, // Boros Charm
    ],
    treasures: 0,
    poison: 0,
    upgrades: [],
  },
  {
    hand: [
      { instanceId: "s1-h0", scryfallId: "82d5ce46-7118-4ede-ba1d-c387e7ce16e7" }, // Mantis Rider
      { instanceId: "s1-h1", scryfallId: "0b1a46ab-95cb-4c24-924f-fc2afd4fcac7" }, // Mother of Runes
      { instanceId: "s1-h2", scryfallId: "73f24785-c7b3-46ab-833e-666af3d86c63" }, // Voice of Victory
    ],
    basics: [
      { instanceId: "s1-b0", scryfallId: "b1623d57-4729-4796-b3f7-f1837a05c6ed" }, // Plains
      { instanceId: "s1-b1", scryfallId: "90a57c0e-fa61-45ef-955d-d296403967d5" }, // Island
      { instanceId: "s1-b2", scryfallId: "eace2c85-976c-425e-9800-5a6ccbd91b56" }, // Mountain
    ],
    sideboard: [
      { instanceId: "s1-sb0", scryfallId: "5d6b5054-2224-4f68-9d82-3ed17c5dacc4" }, // Dovin's Veto
    ],
    treasures: 0,
    poison: 0,
    upgrades: [],
  },
];

const match = PitfightMatch.create({ stage: 3, seed: 7n, builds });
try {
  for (const seat of [0, 1] as const) {
    const { board, visibleInstances } = match.viewerState(seat);
    console.log(seat, board.agent.life, visibleInstances);
  }

  for (let step = 0; step < 512 && !match.isGameOver(); step++) {
    const chooser = match.currentChooser()!;
    const decision = match.viewerState(chooser).decision!;
    const offer = decision.offers[0];

    const { receipt } = match.applyCommand(chooser, {
      commandId: `cmd-${decision.revision}`,
      expectedRevision: decision.revision,
      offerId: offer.id,
      objectPreconditions: decision.objectCandidates.filter(
        (c) => c.offerId === offer.id,
      ),
    });
    console.log(offer.label, receipt.afterRevision);
  }

  // Reaching the host decision limit does not count as a draw.
  if (match.isGameOver()) {
    const result = match.result()!;
    console.log(result);
    // Host-only replay string (managym-snapshot-v1; never send to players)
    const replayJson = match.exportReplayJson();
    const restored = PitfightMatch.fromReplayJson(replayJson, builds);
    console.log("digest matched:", restored.stateDigest() === match.stateDigest());
    restored.dispose();
  }
} finally {
  match.dispose();
}
```

With seed `7n` and this first-offer policy, seat 1 wins on life. The surviving Treasure counts are `[1, 0]`. Neither seat carries poison or revealed Upgrades.

## Loading the WebAssembly asset

`initPitfight(source?)` accepts no argument or a `string | URL | Request | Response | ArrayBuffer | ArrayBufferView | WebAssembly.Module`.

- **Plain static HTTP:** call `await initPitfight()` with no arguments. It loads `new URL("./wasm/managym_pitfight_wasm_bg.wasm", import.meta.url)` relative to `dist/index.js` with zero external requests.
- **Vite:** import the `.wasm` asset URL explicitly via the `"./wasm"` package subpath (or add `"managym-pitfight-wasm"` to `optimizeDeps.exclude` in `vite.config.ts`):

  ```ts
  import { initPitfight } from "managym-pitfight-wasm";
  import wasmUrl from "managym-pitfight-wasm/wasm?url";

  await initPitfight(wasmUrl);
  ```

- **Node.js (trusted online server, no browser DOM or `fetch`):**

  ```ts
  import { readFile } from "node:fs/promises";
  import { initPitfight } from "managym-pitfight-wasm";

  const wasmBytes = await readFile(
    new URL(import.meta.resolve("managym-pitfight-wasm/wasm")),
  );
  await initPitfight(wasmBytes);
  ```

- **Recovery on loader failure:** if `initPitfight()` rejects (for example, 404 or corrupted `.wasm`), it throws `PitfightError` (`code: "init_failed"`) and resets initialization state so a subsequent call with a valid `source` can succeed. Calling any match or pool function before initialization throws `PitfightError` (`code: "not_initialized"`).

## Card identity, printing IDs, and distinct copies

Pitfight identifies submitted cards by Scryfall printing UUID (`scryfallId`), never by card name. Card names (such as `"Lightning Bolt"`) fail closed with `PitfightError` (`code: "unmapped_scryfall_id"`).

### Bundled printing table and future reprints

The WASM binary embeds a sorted lookup table covering all paper Scryfall printing UUIDs for:

- All 250 pinned Crucible pool cards (`managym/src/pitfight/pool.tsv`)
- The 4 base Upgrade Conspiracies (`Brago's Favor`, `Immediate Action`, `Muzzio's Preparations`, `Unexpected Potential`)
- The 5 basic lands (`Plains`, `Island`, `Swamp`, `Mountain`, `Forest`)

Inspect the default Crucible pool or test a printing UUID before submitting a build:

```ts
import { resolvePitfightCard, listPitfightPool } from "managym-pitfight-wasm";

const entry = resolvePitfightCard("09fd2d9c-1793-4beb-a3fb-7a869f660cd4");
// { kind: "pool", scryfallId: "09fd2d9c-...", oracleId: "...", name: "Bonecrusher Giant", faces: ["Bonecrusher Giant", "Stomp"] }

const pool = listPitfightPool(); // 250 default Crucible entries: { oracleId, name, faces }
```

`listPitfightPool()` and `catalog.poolSize` always describe the default 250-card Crucible pool.

For new reprints or custom-pool cards outside the bundled table, pass an optional `printingMap` (`Record<string, string>` mapping lowercase `scryfallId` -> `oracleId`) to `PitfightMatch.create`, `PitfightMatch.fromReplayJson`, or `resolvePitfightCard`. Only the trusted host should supply this map because it can override bundled entries. The resolver checks `printingMap` first and then the bundled table.

`resolvePitfightCard(scryfallId, printingMap?)` checks the 5 basic lands (`kind: "basic"`) and 4 base Upgrades (`kind: "upgrade"`) first, then Managym's full supported catalog (`kind: "pool"`), and returns `null` for unsupported cards. `kind: "pool"` means a poolable catalog card — not membership in a particular match's `cardPool`. Pool membership is checked when `PitfightMatch.create` runs.

### Basics and Upgrades

Submit three basics, each with either a printing UUID or a land type such as `{ instanceId: "b1", land: "Mountain" }`. For each Upgrade, supply either a printing UUID or a base `kind`. This example names Stomp, the second face of Bonecrusher Giant (CR 201.4f).

```ts
const upgrade = {
  instanceId: "u1",
  kind: "immediate_action",
  targetScryfallId: "09fd2d9c-1793-4beb-a3fb-7a869f660cd4",
  targetFaceIndex: 1, // defaults to the first face (0)
  revealed: false,   // true if already face up from an earlier round
} satisfies import("managym-pitfight-wasm").UpgradeInstance;
```

### Preserving distinct copies across zones

Every submitted `instanceId` must be a non-empty string unique across the match (including repeated basic lands such as three `Mountain`s and repeated Upgrades).

Because a physical card changes engine object IDs as it moves between zones (card row in hand/graveyard/exile, permanent on the battlefield, spell on the stack), `match.viewerState(seat)` attaches `visibleInstances`, keyed by stringified engine ID:

- `board.agent_cards[i].id` and `board.opponent_cards[i].id` (hand, graveyard, exile, and Command-zone Upgrades)
- `board.agent_permanents[i].id` and `board.opponent_permanents[i].id`
- `board.stack_objects[i].card.id` (for spells on the stack)
- `board.agent_sideboard[i].candidate_id`

Each entry is `{ instanceId, scryfallId, seat, section, index }`, where `scryfallId` is `string | null` (`null` when a basic or Upgrade was submitted by `land`/`kind` instead of `scryfallId`), `index` is the original submission position within the section, and `section` is `"hand" | "sideboard" | "basic" | "upgrade"`.

`visibleInstances` includes only objects whose identity that viewer is allowed to see right now. Tokens, copies, hidden opponent hand/sideboard cards, face-down aliases, and opponent unrevealed Upgrades are omitted. At game end, `match.result().revealedUpgrades[seat]` includes each revealed Upgrade's submitted `instanceId` and `scryfallId` alongside `kind` and `chosenName`, and never exposes unrevealed Upgrades.

## Custom card pools and open build visibility

By default, `PitfightMatch.create` uses the pinned 250-card Crucible pool and `"closed"` build visibility. Trusted hosts can override either setting per match on `PitfightConfig`:

- `cardPool?: string[]` — an explicit set of cards from Managym's supported catalog, identified by **Oracle ID**, canonical catalog name (e.g. `"Delver of Secrets"`), or combined face name (e.g. `"Delver of Secrets // Insectile Aberration"`). Pool entries name cards, never Scryfall printing UUIDs.
- `buildVisibility?: "closed" | "open"` — defaults to `"closed"`. This sets the engine’s `DecklistDisclosure`. A closed replay stores `"disclosure": "closed"` on both entries in `player_configs`. An open replay omits that field on both entries.

This browser example filters unsupported printings before creating a match. Use `resolvePitfightCard` to identify missing cards because `invalid_pool` does not name the offending entry. For Node.js, use the [Node loader](#loading-the-webassembly-asset) for initialization.

```ts
import {
  initPitfight,
  PitfightMatch,
  resolvePitfightCard,
  type PitfightCardInfo,
  type PrintingMap,
  type SeatBuild,
} from "managym-pitfight-wasm";

await initPitfight();

// 1. Start from the host's cube rows ({ scryfallId, oracleId })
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

const printingMap: PrintingMap = Object.fromEntries(
  cubeRows.map((row) => [row.scryfallId.toLowerCase(), row.oracleId]),
);

// Keep supported poolable cards (null = unsupported; basics are also accepted in cardPool if included)
const cardPool = cubeRows
  .map((row) => resolvePitfightCard(row.scryfallId, printingMap))
  .filter((card): card is Extract<PitfightCardInfo, { kind: "pool" }> => card?.kind === "pool")
  .map((card) => card.oracleId);

// 2. Submit builds using printings from the custom pool and an open build policy
const builds: [SeatBuild, SeatBuild] = [
  {
    hand: [
      { instanceId: "s0-h0", scryfallId: "f9b2ff2a-6dfe-4635-8da2-22d525e82b94" }, // Shock
      { instanceId: "s0-h1", scryfallId: "d4f1cc9e-4f99-4c26-ac1b-8ef069fa8ceb" }, // Llanowar Elves
      { instanceId: "s0-h2", scryfallId: "367dbefe-3366-408e-9fcf-7dc00f8cc201" }, // Giant Growth
    ],
    basics: [
      { instanceId: "s0-b0", land: "Mountain" },
      { instanceId: "s0-b1", land: "Forest" },
      { instanceId: "s0-b2", land: "Forest" },
    ],
    sideboard: [
      { instanceId: "s0-sb0", scryfallId: "f8ac5006-91bd-4803-93da-f87cf196dd2f" }, // Serra Angel
    ],
    treasures: 0,
    poison: 0,
    upgrades: [],
  },
  {
    hand: [
      { instanceId: "s1-h0", scryfallId: "11bf83bb-c95b-4b4f-9a56-ce7a1816307a" }, // Delver of Secrets
      { instanceId: "s1-h1", scryfallId: "958262ec-8e52-40cf-a9fd-a60e42643e15" }, // Opt
      { instanceId: "s1-h2", scryfallId: "8512f2c1-6361-4b79-843f-80b6bceeeb99" }, // Unsummon
    ],
    basics: [
      { instanceId: "s1-b0", land: "Island" },
      { instanceId: "s1-b1", land: "Island" },
      { instanceId: "s1-b2", land: "Island" },
    ],
    sideboard: [
      { instanceId: "s1-sb0", scryfallId: "2722d7e2-61c6-4934-9c21-875ee78fd06c" }, // Disenchant
    ],
    treasures: 0,
    poison: 0,
    upgrades: [
      {
        instanceId: "s1-u0",
        kind: "immediate_action",
        targetScryfallId: "11bf83bb-c95b-4b4f-9a56-ce7a1816307a",
        targetFaceIndex: 1, // Insectile Aberration
        revealed: false,
      },
    ],
  },
];

const match = PitfightMatch.create({
  stage: 3,
  seed: 7n,
  builds,
  cardPool,
  buildVisibility: "open",
  printingMap,
});
try {
  const seat0 = match.viewerState(0);
  console.log("supported pool size:", cardPool.length);
  console.log("opponent main:", seat0.buildLists?.opponent.main);
  console.log("opponent sideboard:", seat0.buildLists?.opponent.sideboard);

  // 3. Restore from replay without passing cardPool or buildVisibility
  const replayJson = match.exportReplayJson();
  const restored = PitfightMatch.fromReplayJson(replayJson, builds, printingMap);
  try {
    console.log("digest matched:", restored.stateDigest() === match.stateDigest());
  } finally {
    restored.dispose();
  }
} finally {
  match.dispose();
}
```

Representative result:

```text
supported pool size: 8
opponent main: [
  { oracleId: "edd531b9-f615-4399-8c8c-1c5e18c4acbf", name: "Delver of Secrets", count: 1 },
  { oracleId: "b2c6aa39-2d2a-459c-a555-fb48ba993373", name: "Island", count: 3 },
  { oracleId: "713332c1-5bd8-400f-bfff-c1ca0697a043", name: "Opt", count: 1 },
  { oracleId: "837182db-1bf3-4a2c-bd01-1af9d9873561", name: "Unsummon", count: 1 }
]
opponent sideboard: [
  { oracleId: "a7e97fa9-4b72-4548-b854-5be5f18a6f1a", name: "Disenchant", count: 1 }
]
digest matched: true
```

Key rules for custom pools and open builds:

- **Pool is a set; builds stay singleton:** repeated entries for the same card in `cardPool` are deduplicated by Oracle ID (so non-singleton cube lists are accepted as written), while each seat's `hand` + `sideboard` stays singleton under every pool (`invalid_build` on duplicate cards).
- **What `cardPool` rejects (`invalid_pool`):** empty arrays, unknown or unsupported cards, Conspiracies (CR 315.3), back-face-only names (such as `"Stomp"` or `"Insectile Aberration"`), and Scryfall printing UUIDs.
- **Pool vs. build errors:** a valid catalog card (or basic/Upgrade extra) submitted in `hand`, `sideboard`, or `upgrade.targetScryfallId` that is missing from the match's `cardPool` fails with `invalid_build`; an unmapped printing UUID or a `printingMap` entry pointing to an unsupported Oracle ID fails with `unmapped_scryfall_id`. `basics` and `upgrades` resolve independently of `cardPool`.
- **What `"open"` exposes (`viewerState.buildLists`):** in `"open"` mode, `match.viewerState(seat)` attaches `buildLists: { agent, opponent }`, where each `BuildList` has `{ main, sideboard }` arrays of `{ oracleId, name, count }` sorted by canonical name (`buildLists` is omitted in `"closed"` mode). Because a Pitfight main deck is the seat's starting hand plus three basic lands, open build lists show the opponent's whole starting hand as a multiset (alongside the engine's `board.opponent.main_counts`, `unseen_counts`, `sideboard_counts`, and `remaining_sideboard_counts`).
- **What stays private in `"open"` mode:** face-down Upgrades and their chosen names (such as seat 1's `s1-u0` above), unrevealed opponent hand and sideboard object identities (`visibleInstances`, `instanceId`, `scryfallId`, `board.opponent_cards`), `seed`, and `exportReplayJson()` remain private to their owner/host through game end.
- **Restoring custom-pool and open replays:** `PitfightMatch.fromReplayJson(replayJson, builds, printingMap?)` keeps its three-argument signature — it does not take `cardPool` or `buildVisibility`. It reads `disclosure` from `replay.player_configs`, re-admits `builds` against Managym's supported catalog (using `printingMap` for any printings outside the bundled table), and checks that `format` and `player_configs` match the replay start. Changes to the admitted cards or a conflicting disclosure fail with `invalid_replay`. Keep the original instance labels and printing IDs alongside the replay. The snapshot cannot verify those labels or distinguish equivalent reprints.

## Trusted local / Puppet demo vs. competitive online multiplayer

> [!CAUTION]
> **Do not run `PitfightMatch` inside an untrusted browser for competitive multiplayer.** Any browser holding a `PitfightMatch` instance has both seats' hidden hands, sideboards, unrevealed Upgrade targets, `seed`, and full replay state in WASM memory.

- **Trusted local / Puppet demo:** Both seats share one browser (such as `example/index.html`) for local playtesting, Puppet games, or offline debugging. The page can call `viewerState(0)` and `viewerState(1)` directly.
- **Competitive online multiplayer (`pitfightmtg.com`):** Run the exact same `managym-pitfight-wasm` package inside a trusted host (Node.js server or edge Worker):
  1. Host creates `PitfightMatch` with both players' submitted builds and a server-owned `seed`.
  2. Host sends **only** `match.viewerState(0)` to seat 0's browser and **only** `match.viewerState(1)` to seat 1's browser.
  3. When seat `s` submits a command, the host calls `match.applyCommand(s, command)` — deriving the seat from the authenticated session and passing the original revision and ordered object preconditions unchanged.
  4. On success, the host sends fresh `match.viewerState(0)` and `match.viewerState(1)` payloads to their respective browsers (and `match.result()` once `match.isGameOver()` is `true`).
  5. **Never transmit** the raw opposing `SeatBuild` (even in `"open"` mode, where `viewerState(seat).buildLists` projects only the allowed card multisets without unrevealed Upgrade targets or `instanceId`/`scryfallId` identities), match `seed`, `stateDigest()`, `exportReplayJson()`, or unrevealed Upgrade targets to opposing browsers.

Only the current chooser sees a non-null `decision`. At game end, `currentChooser()` returns `null` and `result()` changes from `null` to the outcome and carryover. The `receipt` and updated `viewerState` returned by `applyCommand` belong to the acting seat.

Set a host decision limit (for example, 512 decisions) and keep it distinct from a rules draw: because Pitfight has no empty-library loss, two players can decline attacks indefinitely. (When neither seat can act at all, the engine surfaces a legal priority pass after four turn changes without input.)

## Deterministic seeds, replays, and cleanup

- **Exact 64-bit seeds:** `seed` accepts `bigint`, `number`, or base-10 unsigned integer `string` in `[0, 2^64 - 1]`. Passing a JS `number` outside `[0, Number.MAX_SAFE_INTEGER]` (or negative / `NaN` / fractional) fails closed with `invalid_seed`. Use `bigint` (e.g. `9007199254740993n`) or `string` for seeds above `2^53 - 1`. All randomness comes strictly from this seed; no ambient RNG is used.
- **Interchangeable replays:** `match.exportReplayJson()` emits a standard `managym-snapshot-v1` JSON string identical to native `managym` (host-only; contains both private builds and the seed). Pass the raw string directly to `PitfightMatch.fromReplayJson(replayJson, builds, printingMap?)` — do **not** run it through JS `JSON.parse` / `JSON.stringify`, which silently rounds 64-bit seeds above `2^53 - 1`. `fromReplayJson` reads `disclosure` from the replay, validates `builds` against Managym's supported catalog (no `cardPool` argument needed), and checks `format` and `player_configs` against the replay start. Keep the original builds (and `printingMap`, if custom printings were used) alongside the replay because the snapshot cannot authenticate instance labels or distinguish equivalent reprints. The loader re-attaches `instanceId` / `scryfallId` labels so `visibleInstances`, `buildLists`, and `revealedUpgrades` match the live game.
- **Deterministic cleanup:** `PitfightMatch` owns WASM linear memory. Call `match.dispose()` when finished (idempotent), or use `using match = PitfightMatch.create(...)` via `[Symbol.dispose]()`. Calling any method on a disposed match throws `PitfightError` (`code: "disposed"`).

## PitfightError codes

Every rejected `applyCommand` leaves `revision()` and `stateDigest()` unchanged and never includes opponent private state in the error message.

| `code` | Trigger |
| --- | --- |
| `not_initialized` | API called before `initPitfight()` succeeded |
| `init_failed` | WASM fetch, compile, or instantiate failed (state reset for retry) |
| `disposed` | Method called after `match.dispose()` |
| `invalid_seed` | Seed is negative, fractional, `NaN`, `> 2^64 - 1`, or an unsafe JS `number` (`> 2^53 - 1`) |
| `invalid_pool` | Explicit `cardPool` is empty or contains an unknown, unsupported, Conspiracy, back-face-only, or printing-UUID entry |
| `invalid_build` | Stage outside `3..=7`, `hand.length !== stage`, `poison >= 10`, duplicate pool card in a seat's `hand` + `sideboard`, card outside the selected `cardPool`, invalid `targetFaceIndex`, invalid `buildVisibility`, or malformed build shape |
| `unmapped_scryfall_id` | Unknown printing UUID, card name passed as ID, or `printingMap` target outside Managym's supported catalog and base basics/Upgrades |
| `duplicate_instance_id` | Empty or repeated `instanceId` across submitted builds |
| `invalid_seat` | `seat` is not `0` or `1` |
| `wrong_seat` | `applyCommand` called for a seat other than `currentChooser()` |
| `game_over` | `applyCommand` called after `isGameOver()` is `true` |
| `stale_revision` | `command.expectedRevision !== match.revision()` |
| `unknown_offer` | `command.offerId` is not present in the current decision frame |
| `malformed_command` | Missing or invalid fields on `BoundCommand` |
| `illegal_command` | Engine rejected the command (for example, invalid or stale `objectPreconditions`) |
| `invalid_replay` | Malformed, tampered, non-Pitfight replay JSON, invalid or mismatched `disclosure`, or `builds` do not match the replay's `format` / `player_configs` start |

## Scope boundary and unsupported features

| Layer | Owns |
| --- | --- |
| **`managym-pitfight-wasm` (Fight rules)** | Default 250-card Crucible pool or host-supplied catalog pool validation, starting life (`10`), 3 starting basics + carried-over Treasures, `stage`-card starting hand and max hand size, empty library without deck-out loss (CR 704.5b override), pregame Companion/Leyline/Chancellor/`Providence` choices, sideboard Wishes/Companions, base Hidden Agenda Upgrades, `"closed"` or `"open"` build visibility (`buildVisibility`), hidden-information privacy, legal offers, deterministic replay, and terminal carryover (`outcome`, `lossReasons`, `survivingTreasures`, `revealedUpgrades`, `finalPoison`). |
| **Host (`pitfightmtg.com`)** | Draft phase, pack dealing, Treasure rerolls, pool tracking, cross-seat uniqueness, pairings, Finals / Ghost / Sudden Death, play/draw ordering (`builds[0]` goes first), mapping `draw` to double-loss, computing post-Fight poison (`1 + revealed opponent upgrades`), enforcing the 5-Treasure cap and +1 wrap-up Treasure, UI, and networking. |
| **Excluded optional mods** | Vanguards, Constructed 100-card battlers, extra Upgrades / stickers, Faster Pace, High Skill & Minimal Shuffling, "Drawing a card creates a Treasure", and "Add a Library". |

Known engine details (inherited from `managym/src/pitfight/README.md`):

- **Companion legality:** enforced per CR 103.2b / CR 702.139a against the seat's starting deck (`hand` + 3 basic lands).

## Release handoff and rebuilding from source

### Obtaining and verifying the archive

- **Archive filename:** `managym-pitfight-wasm-0.4.0.tgz` (version tracks `managym/Cargo.toml`).
- **PR CI artifact:** `.github/workflows/pitfight-wasm.yml` uploads `pitfight-wasm-package`, containing `managym-pitfight-wasm-0.4.0.tgz` and `SHA256SUMS.txt`. PR artifacts may expire or require GitHub authentication; for handoff, share `managym-pitfight-wasm-0.4.0.tgz` and `SHA256SUMS.txt` directly.
- **Verify integrity before consuming:**

  ```bash
  # macOS
  shasum -a 256 -c SHA256SUMS.txt

  # Linux
  sha256sum -c SHA256SUMS.txt
  ```

- **Contents:** `package.json`, `dist/` (ESM + `.d.ts` + optimized `.wasm`), `example/` (runnable static demo), `README.md`, `LICENSE`, `THIRD_PARTY_NOTICES.txt`, and `manifest.json` (version, pool and WASM SHA-256 digests, and WASM sizes).

### Static asset hosting

When hosting the unpacked files or bundled `.wasm` behind a CDN or static web server:

- Serve `.wasm` with `Content-Type: application/wasm` (required for `WebAssembly.instantiateStreaming`).
- Enable gzip or brotli compression (`Content-Encoding: br` or `gzip`) on `.wasm` and `.js` assets.
- Serve versioned asset paths with long-lived immutable cache headers (`Cache-Control: public, max-age=31536000, immutable`).
- No runtime requests are made outside the configured `.wasm` origin.

### Rebuilding from a release tag

Prerequisites: Rust toolchain with `wasm32-unknown-unknown` target (`rustup target add wasm32-unknown-unknown`), `wasm-bindgen-cli` (`0.2.130`), and Node.js 24.2+ with npm. The lockfile pins TypeScript and Binaryen.

```bash
# Set RELEASE_TAG to a tag containing pitfight/ in a clean checkout.
git checkout --detach "${RELEASE_TAG:?set RELEASE_TAG}"
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --locked --version 0.2.130
npm ci --prefix pitfight

# Run Rust unit tests for the binding and printing map
cargo test --locked --manifest-path pitfight/Cargo.toml --lib

# Build pitfight/dist/managym-pitfight-wasm-0.4.0.tgz (prints SHA-256, raw/gzip/brotli sizes, and manifest)
node pitfight/scripts/build.mjs

# Verify the exact unpacked archive outside the repo in headless Chromium and Node
pitfight/node_modules/.bin/playwright-core install --with-deps chromium --only-shell
node pitfight/tests/browser_test.mjs --archive pitfight/dist/managym-pitfight-wasm-*.tgz
```

## License

MIT — see `LICENSE` and `THIRD_PARTY_NOTICES.txt` inside the archive. Unofficial Fan Content permitted under the Wizards of the Coast Fan Content Policy.
