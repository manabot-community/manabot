# `managym-pitfight-wasm`

Standalone WebAssembly and TypeScript bindings for 1v1 Pitfight (`managym::pitfight`), with no Python, Academy, training stack, or backend server dependencies.

- Runs the exact same Rust rules engine, 250-card Crucible pool, hidden-information privacy, and `managym-snapshot-v1` replay format as native `managym`.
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

In a browser, start a deterministic Round 1 (`stage: 3`) Fight from Pitfight card instances (`instanceId` + Scryfall printing `scryfallId`), read per-viewer state, apply bound commands, inspect terminal carryover, verify replay, and free WASM memory:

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
  // 3. Project viewer-safe state for each seat (opponent hand is hidden)
  const seat0 = match.viewerState(0);
  const seat1 = match.viewerState(1);
  const firstHandCard = seat0.board.agent_cards[0];
  console.log(
    `seat 0: life=${seat0.board.agent.life} hand=${seat0.board.agent.zone_counts[1]} opp_hand=${seat0.board.opponent.zone_counts[1]} (hidden)`,
  );
  console.log(
    "first hand instance:",
    seat0.visibleInstances[String(firstHandCard.id)],
  );
  console.log(
    `seat 1: life=${seat1.board.agent.life} chooser=${seat1.currentChooser} hasDecision=${seat1.decision !== null}`,
  );

  // 4. Inspect legal offers for the current chooser and apply one bound command
  for (let step = 0; step < 512 && !match.isGameOver(); step++) {
    const chooser = match.currentChooser()!;
    const view = match.viewerState(chooser);
    const decision = view.decision!;
    // In a UI, use the clicked offer and the decision that rendered it.
    const offer = decision.offers[0];

    const { receipt } = match.applyCommand(chooser, {
      commandId: `cmd-${decision.revision}`,
      expectedRevision: decision.revision,
      offerId: offer.id,
      objectPreconditions: decision.objectCandidates.filter(
        (c) => c.offerId === offer.id,
      ),
    });
    console.log(
      `applied offer ${offer.id} (${offer.label}): rev ${receipt.beforeRevision} -> ${receipt.afterRevision}`,
    );
  }

  // 5. A host decision limit does not count as a draw.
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

Representative initial output:

```text
pool=250 printings=6170
seat 0: life=10 hand=3 opp_hand=3 (hidden)
first hand instance: { instanceId: 's0-h1', scryfallId: 'd573ef03-4730-45aa-93dd-e45ac1dbaf4a', seat: 0, section: 'hand', index: 1 }
seat 1: life=10 chooser=0 hasDecision=false
applied offer 0 (PriorityCastSpell): rev 1 -> 2
```

When the Round 1 builds above are played to completion by always choosing the first offer (`seed: 7n`), `match.result()` returns:

```json
{
  "outcome": { "kind": "winner", "seat": 1 },
  "lossReasons": ["life_total", null],
  "survivingTreasures": [1, 0],
  "revealedUpgrades": [[], []],
  "finalPoison": [0, 0]
}
```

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

Inspect the pinned pool or test a printing UUID before submitting a build:

```ts
const entry = resolvePitfightCard("09fd2d9c-1793-4beb-a3fb-7a869f660cd4");
// { kind: "pool", scryfallId: "09fd2d9c-...", oracleId: "...", name: "Bonecrusher Giant", faces: ["Bonecrusher Giant", "Stomp"] }

const pool = listPitfightPool(); // 250 entries: { oracleId, name, faces }
```

If a newly released reprint printing UUID is not yet in the bundled table, pass an optional `printingMap` (`Record<string, string>` mapping lowercase `scryfallId` -> `oracleId`) to `PitfightMatch.create`, `PitfightMatch.fromReplayJson`, or `resolvePitfightCard`. Only the trusted host should supply this map because it can override bundled entries. The resolver checks `printingMap` first and then the bundled table, and still requires the resolved `oracleId` to belong to the pinned Crucible pool, base Upgrades, or basic lands.

### Basics and Upgrades

`basics` and `upgrades` use discriminated unions so each entry carries one unambiguous identity field:

```ts
// Basics: identify by Scryfall printing UUID or by basic land type
type BasicLand = "Plains" | "Island" | "Swamp" | "Mountain" | "Forest";
type BasicInstance =
  | { instanceId: string; scryfallId: string }
  | { instanceId: string; land: BasicLand };

// Upgrades: identify by Scryfall printing UUID or by base Upgrade kind
type UpgradeKind =
  | "bragos_favor"
  | "immediate_action"
  | "muzzios_preparations"
  | "unexpected_potential";

type UpgradeInstance = (
  | { instanceId: string; scryfallId: string }
  | { instanceId: string; kind: UpgradeKind }
) & {
  targetScryfallId: string; // printing UUID of a card in the pinned 250-card pool
  targetFaceIndex?: 0 | 1;  // defaults to 0; set 1 for the second face of a split/adventure/DFC card (CR 201.4f)
  revealed: boolean;        // true if already face up from an earlier round
};
```

For example, naming `"Stomp"` on `Bonecrusher Giant // Stomp` with `Immediate Action` uses `Bonecrusher Giant`'s `targetScryfallId` with `targetFaceIndex: 1` (no card name string required).

### Preserving distinct copies across zones

Every submitted `instanceId` must be a non-empty string unique across the match (including repeated basic lands such as three `Mountain`s and repeated Upgrades).

Because a physical card changes engine object IDs as it moves between zones (card row in hand/graveyard/exile, permanent on the battlefield, spell on the stack), `match.viewerState(seat)` attaches `visibleInstances`, keyed by stringified engine ID:

- `board.agent_cards[i].id` and `board.opponent_cards[i].id` (hand, graveyard, exile, and Command-zone Upgrades)
- `board.agent_permanents[i].id` and `board.opponent_permanents[i].id`
- `board.stack_objects[i].card.id` (for spells on the stack)
- `board.agent_sideboard[i].candidate_id`

Each entry is `{ instanceId, scryfallId, seat, section, index }`, where `scryfallId` is `string | null` (`null` when a basic or Upgrade was submitted by `land`/`kind` instead of `scryfallId`) and `section` is `"hand" | "sideboard" | "basic" | "upgrade"`.

`visibleInstances` includes only objects whose identity that viewer is allowed to see right now. Tokens, copies, hidden opponent hand/sideboard cards, face-down aliases, and opponent unrevealed Upgrades are omitted. At game end, `match.result().revealedUpgrades[seat]` includes each revealed Upgrade's submitted `instanceId` and `scryfallId` alongside `kind` and `chosenName`, and never exposes unrevealed Upgrades.

## Trusted local / Puppet demo vs. competitive online multiplayer

> [!CAUTION]
> **Do not run `PitfightMatch` inside an untrusted browser for competitive multiplayer.** Any browser holding a `PitfightMatch` instance has both seats' hidden hands, sideboards, unrevealed Upgrade targets, `seed`, and full replay state in WASM memory.

- **Trusted local / Puppet demo:** Both seats share one browser (such as `example/index.html`) for local playtesting, Puppet games, or offline debugging. The page can call `viewerState(0)` and `viewerState(1)` directly.
- **Competitive online multiplayer (`pitfightmtg.com`):** Run the exact same `managym-pitfight-wasm` package inside a trusted host (Node.js server or edge Worker):
  1. Host creates `PitfightMatch` with both players' submitted builds and a server-owned `seed`.
  2. Host sends **only** `match.viewerState(0)` to seat 0's browser and **only** `match.viewerState(1)` to seat 1's browser.
  3. When seat `s` submits a command, the host calls `match.applyCommand(s, command)` — deriving the seat from the authenticated session and passing the original revision and ordered object preconditions unchanged.
  4. On success, the host sends fresh `match.viewerState(0)` and `match.viewerState(1)` payloads to their respective browsers (and `match.result()` once `match.isGameOver()` is `true`).
  5. **Never transmit** the opposing build, match `seed`, `stateDigest()`, `exportReplayJson()`, or unrevealed Upgrade targets to opposing browsers.

After an accepted command, both seats should re-read `viewerState(seat)`. `applyCommand` returns the acting seat's `receipt` and updated `viewerState`; there is no separate event-cursor API.

Set a host decision limit (for example, 512 decisions) and keep it distinct from a rules draw: because Pitfight has no empty-library loss, two players can decline attacks indefinitely. (When neither seat can act at all, the engine surfaces a legal priority pass after four turn changes without input.)

## Deterministic seeds, replays, and cleanup

- **Exact 64-bit seeds:** `seed` accepts `bigint`, `number`, or base-10 unsigned integer `string` in `[0, 2^64 - 1]`. Passing a JS `number` outside `[0, Number.MAX_SAFE_INTEGER]` (or negative / `NaN` / fractional) fails closed with `invalid_seed`. Use `bigint` (e.g. `9007199254740993n`) or `string` for seeds above `2^53 - 1`. All randomness comes strictly from this seed; no ambient RNG is used.
- **Interchangeable replays:** `match.exportReplayJson()` emits a standard `managym-snapshot-v1` JSON string identical to native `managym` (host-only; contains both private builds and the seed). Pass the raw string directly to `PitfightMatch.fromReplayJson(replayJson, builds, printingMap?)` — do **not** run it through JS `JSON.parse` / `JSON.stringify`, which silently rounds 64-bit seeds above `2^53 - 1`. `fromReplayJson` checks the resolved engine builds against the replay start. Keep the original builds alongside the replay because the snapshot cannot authenticate instance labels or distinguish equivalent reprints. The loader re-attaches `instanceId` / `scryfallId` labels so `visibleInstances` and `revealedUpgrades` match the live game.
- **Deterministic cleanup:** `PitfightMatch` owns WASM linear memory. Call `match.dispose()` when finished (idempotent), or use `using match = PitfightMatch.create(...)` via `[Symbol.dispose]()`. Calling any method on a disposed match throws `PitfightError` (`code: "disposed"`).

## API reference

### Module exports

| Export | Signature | Notes |
| --- | --- | --- |
| `initPitfight` | `(source?: WasmSource) => Promise<PitfightCatalogInfo>` | Must resolve before other calls; retries cleanly after failure |
| `resolvePitfightCard` | `(scryfallId: string, printingMap?: PrintingMap) => PitfightCardInfo \| null` | Resolves pool card, base Upgrade, or basic land; `null` if unmapped |
| `listPitfightPool` | `() => PitfightPoolEntry[]` | Returns all 250 pinned Crucible pool entries (`oracleId`, `name`, `faces`) |
| `PitfightMatch.create` | `(config: PitfightConfig) => PitfightMatch` | Validates stage, exact `u64` seed, printings, unique `instanceId`s, and pool rules |
| `PitfightMatch.fromReplayJson` | `(replayJson: string, builds: [SeatBuild, SeatBuild], printingMap?: PrintingMap) => PitfightMatch` | Restores `managym-snapshot-v1` replay and re-attaches instance labels |
| `PitfightError` | `class extends Error { readonly code: PitfightErrorCode }` | Structured fail-closed error type |

### `PitfightMatch` methods

| Method | Returns | Visibility |
| --- | --- | --- |
| `isGameOver()` | `boolean` | Public |
| `currentChooser()` | `0 \| 1 \| null` | Public (`null` when terminal) |
| `revision()` | `number` | Public |
| `viewerState(seat: 0 \| 1)` | `PitfightViewerState` | Send **only** to `seat` |
| `applyCommand(seat: 0 \| 1, command: BoundCommand)` | `PitfightTransition` (`{ receipt, viewerState }`) | Host validates acting `seat` |
| `result()` | `PitfightResult \| null` | Public once `isGameOver()` is `true` |
| `stateDigest()` | `string` | **Host-only** (commits hidden state) |
| `exportReplayJson()` | `string` (`managym-snapshot-v1`) | **Host-only** (contains private builds and seed) |
| `dispose()` / `[Symbol.dispose]()` | `void` | Frees WASM memory |

### `PitfightError` codes

Every rejected `applyCommand` leaves `revision()` and `stateDigest()` unchanged and never includes opponent private state in the error message.

| `code` | Trigger |
| --- | --- |
| `not_initialized` | API called before `initPitfight()` succeeded |
| `init_failed` | WASM fetch, compile, or instantiate failed (state reset for retry) |
| `disposed` | Method called after `match.dispose()` |
| `invalid_seed` | Seed is negative, fractional, `NaN`, `> 2^64 - 1`, or an unsafe JS `number` (`> 2^53 - 1`) |
| `invalid_build` | Stage outside `3..=7`, `hand.length !== stage`, `poison >= 10`, duplicate pool card in a seat's `hand` + `sideboard`, invalid `targetFaceIndex`, or malformed build shape |
| `unmapped_scryfall_id` | Unknown printing UUID, card name passed as ID, or `printingMap` target outside the pinned pool |
| `duplicate_instance_id` | Empty or repeated `instanceId` across submitted builds |
| `invalid_seat` | `seat` is not `0` or `1` |
| `wrong_seat` | `applyCommand` called for a seat other than `currentChooser()` |
| `game_over` | `applyCommand` called after `isGameOver()` is `true` |
| `stale_revision` | `command.expectedRevision !== match.revision()` |
| `unknown_offer` | `command.offerId` is not present in the current decision frame |
| `malformed_command` | Missing or invalid fields on `BoundCommand` |
| `illegal_command` | Engine rejected the command (for example, invalid or stale `objectPreconditions`) |
| `invalid_replay` | Malformed, tampered, non-Pitfight replay JSON, or `builds` do not match the replay's `format` start |

## Scope boundary and unsupported features

| Layer | Owns |
| --- | --- |
| **`managym-pitfight-wasm` (Fight rules)** | Pinned 250-card Crucible pool validation, starting life (`10`), 3 starting basics + carried-over Treasures, `stage`-card starting hand and max hand size, empty library without deck-out loss (CR 704.5b override), pregame Companion/Leyline/Chancellor/`Providence` choices, sideboard Wishes/Companions, base Hidden Agenda Upgrades, closed-decklist privacy, legal offers, deterministic replay, and terminal carryover (`outcome`, `lossReasons`, `survivingTreasures`, `revealedUpgrades`, `finalPoison`). |
| **Host (`pitfightmtg.com`)** | Draft phase, pack dealing, Treasure rerolls, pool tracking, cross-seat uniqueness, pairings, Finals / Ghost / Sudden Death, play/draw ordering (`builds[0]` goes first), mapping `draw` to double-loss, computing post-Fight poison (`1 + revealed opponent upgrades`), enforcing the 5-Treasure cap and +1 wrap-up Treasure, UI, and networking. |
| **Excluded optional mods** | Vanguards, Constructed 100-card battlers, extra Upgrades / stickers, Faster Pace, High Skill & Minimal Shuffling, "Drawing a card creates a Treasure", and "Add a Library". |

Known engine details (inherited from `managym/src/pitfight/README.md`):

- **Companion legality:** enforced per CR 103.2b / CR 702.139a against the seat's starting deck (`hand` + 3 basic lands).
- **Upgrades modeled as emblems:** base Upgrades run as `ObjectKind::Emblem` in `ZoneType::Command` with Hidden Agenda face-down gating and `TurnFaceUp` special action.
- **`Unexpected Potential` mana spending:** allows any mana type (identical to any color across all 250 pinned Crucible cards, none of which have `{C}` costs).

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

# Build dist/managym-pitfight-wasm-0.4.0.tgz (prints SHA-256, raw/gzip/brotli sizes, and manifest)
node pitfight/scripts/build.mjs

# Verify the exact unpacked archive outside the repo in headless Chromium and Node
pitfight/node_modules/.bin/playwright-core install --with-deps chromium --only-shell
node pitfight/tests/browser_test.mjs --archive pitfight/dist/managym-pitfight-wasm-*.tgz
```

## Licence

MIT — see `LICENSE` and `THIRD_PARTY_NOTICES.txt` inside the archive. Unofficial Fan Content permitted under the Wizards of the Coast Fan Content Policy.
