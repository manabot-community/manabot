# Headless 1v1 Pitfight

`managym::pitfight` is an internal Rust module for playing one 1v1 Pitfight
game on `managym::Env`. By default, the host submits two builds from the pinned
250-card Crucible pool with closed decklists (`DecklistDisclosure::Closed`) and
reads the result and carryover values at game end. Hosts can also supply an
explicit `CardPool` from Managym's supported catalog and choose
`DecklistDisclosure::Open` or `Closed` per match via `FightOptions`.
Ordinary games omit the format from replay and state digests.

## Run the headless example

Round 1 starts at Stage 3 with three-card hands. The Stage 4 scenario adds a
fourth card to each hand and carries over Treasures, poison and Upgrades.

```bash
cargo run --manifest-path managym/Cargo.toml --example pitfight
cargo run --manifest-path managym/Cargo.toml --example pitfight -- --scenario carryover
cargo run --manifest-path managym/Cargo.toml --example pitfight -- --help
```

Representative output (Round 1):

```text
pitfight: round1 (stage=3)
seat 0 view: life=10 poison=0 hand=3 opp_hand=3 (hidden)
seat 1 view: life=10 poison=0 hand=3 opp_hand=3 (hidden)
terminal: Winner(0)
loss_reasons: [None, Some("life_total")]
surviving_treasures: [1, 0]
final_poison: [0, 0]
revealed_upgrades: [[], []]
replay: ok (state_digest matched live)
```

In the carryover example (`pitfight: carryover (stage=4)`), seat 0 wins with
surviving Treasures `[0, 1]` and poison `[3, 1]`. The result shows Muzzio’s
Preparations on Goldspan Dragon. The opposing Upgrade stays hidden.

Replay JSON contains both private builds and belongs only on the host.
The example stops with an error after 512 decisions.
With no empty-library loss, two policies can keep declining attacks indefinitely.
If neither seat can act, even with forced-choice skipping enabled, the engine
offers a legal priority pass after four turn changes without input. Passing
resumes normal play. Set a host decision limit and keep it separate from a
rules draw.

## Embed a Fight in Rust

[The runnable example](../../examples/pitfight.rs) shows both builds and verifies
the replay. To use your own policy, supply two `pitfight::SeatBuild` values in
play order (starting player first), a decision limit and a `choose_action`
function. Give the decision view only to the chooser, who can differ from the
active player.

```rust
use managym::{pitfight, Env};

let fight = pitfight::Fight { stage: 3, builds };
let mut env = Env::new(7, true, false);
env.reset(fight.setup()?)?;

for _ in 0..decision_limit {
    if env.is_game_over() {
        break;
    }
    let seat = env.current_agent_index().ok_or("missing chooser")?;
    let view = env.decision_view(seat)?;
    env.step(choose_action(seat, &view) as i64)?;
}

let result = pitfight::FightResult::read(&env);
```

`pitfight::FightResult::read` returns `None` for an unfinished Fight or an
ordinary game.

### Custom card pools and build visibility

To override the default Crucible pool or enable open build lists, build a
`pitfight::CardPool` from Managym's supported non-Conspiracy catalog and pass
`pitfight::FightOptions` to `Fight::setup_with` (or validate one seat alone
with `SeatBuild::admit_with`):

```rust
use managym::{
    pitfight::{self, BasicLand::*, CardPool, DecklistDisclosure, Fight, FightOptions, SeatBuild},
    Env,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let options = FightOptions {
        pool: CardPool::new([
            "Shock", "Llanowar Elves", "Giant Growth", "Serra Angel",
            "Delver of Secrets // Insectile Aberration", "Opt", "Unsummon", "Disenchant",
        ])?,
        decklists: DecklistDisclosure::Open,
    };
    let seat = |hand: [&str; 3], basics, spare: &str| SeatBuild {
        hand: hand.map(String::from).into(),
        basics,
        sideboard: vec![spare.into()],
        treasures: 0,
        poison: 0,
        upgrades: vec![],
    };
    let builds = [
        seat(["Shock", "Llanowar Elves", "Giant Growth"], [Mountain, Forest, Forest], "Serra Angel"),
        seat(["Delver of Secrets", "Opt", "Unsummon"], [Island; 3], "Disenchant"),
    ];

    // Optional before pairing. setup_with validates both seats.
    builds[0].admit_with(3, &options.pool)?;
    let fight = Fight { stage: 3, builds };
    let mut env = Env::new(7, true, false);
    env.reset(fight.setup_with(&options)?)?;

    let opponent = pitfight::build_list(&env, 1, 0).ok_or("missing open list")?;
    assert_eq!(opponent.main[0].name, "Delver of Secrets");
    assert_eq!(opponent.sideboard[0].name, "Disenchant");
    Ok(())
}
```

- `Fight::setup()` and `SeatBuild::admit(stage)` remain unchanged and delegate
  to `FightOptions::default()` (`CardPool::crucible()` +
  `DecklistDisclosure::Closed`).
- `CardPool` is a **set** of cards: `CardPool::new` deduplicates repeated valid
  entries by canonical `oracle_id` so non-singleton cube lists are accepted as
  written, while each seat's build stays singleton across `hand` + `sideboard`.
- `pitfight::catalog_card(entry)` looks up any supported non-Conspiracy catalog
  card by Oracle ID, canonical printed name, or combined `"face0 // face1"`
  name, returning `Option<PoolCard>`.
- `pitfight::build_list(&env, owner, viewer)` returns `Option<pitfight::BuildList>`
  (`{ main, sideboard }` of `BuildListEntry { oracle_id, name, count }` sorted
  by canonical printed name). It mirrors `game.decklist_known(owner, viewer)`:
  always `Some` for a seat's own list inside Pitfight, `Some` for the opponent
  only in `DecklistDisclosure::Open`, and `None` for the opponent in `Closed`
  mode, out-of-range seats, or outside Pitfight. It reads only immutable
  submitted `deck` and `sideboard` counts — never `command`, hand submission
  order, or object IDs.

### Card and Upgrade identifiers

- **`hand` and `sideboard`** entries identify cards in the active `CardPool`
  (by default, the pinned 250-card Crucible pool in `pool.tsv`, byte-identical
  to `.lf/wave/coverage/targets/crucible.tsv`; or any explicit `CardPool`
  passed to `Fight::setup_with` / `SeatBuild::admit_with`). Each entry may be
  the card's Scryfall Oracle ID, its `managym` catalog name
  (`"Bonecrusher Giant"`, `"Consign // Oblivion"`, `"Delver of Secrets"`), or
  its combined face name (`"Bonecrusher Giant // Stomp"`,
  `"Delver of Secrets // Insectile Aberration"`). All three resolve to the same
  Oracle identity for validation and duplicate detection.
- **`pitfight::SeatBuild.upgrades`** accepts a list of `pitfight::Upgrade` values.
  Set `kind` to `UpgradeKind::BragosFavor`, `ImmediateAction`,
  `MuzziosPreparations` or `UnexpectedPotential`. Set `revealed` to true for
  an Upgrade that is already public. Setup maps each kind to a Conspiracy in
  `PlayerConfig.command`. A visible Upgrade keeps its printed name and reports
  the named card separately in `card.chosen` (`ValueChoice::CardName` in Rust,
  `"card name Great Sable Stag"` in Python). The reveal action pairs both
  names in its label, e.g. `Immediate Action (Great Sable Stag)`.
- **`pitfight::Upgrade.chosen_name`** names a single card face from the active
  `CardPool` per CR 201.4f (`"Bonecrusher Giant"`, `"Stomp"`, `"Consign"`,
  `"Oblivion"`, `"Insectile Aberration"`, `"Claim Territory"`), matching
  `NameVocabulary` and `SourceRelation::ChosenName`. Combined `"A // B"`
  strings are rejected so an Upgrade never silently fails to match spells or
  permanents.
- **`pitfight::FightResult`** carries only post-Fight facts the host cannot read
  directly from `Env`:
  - `outcome`: `pitfight::Outcome::Winner(seat)` or `pitfight::Outcome::Draw { mandatory_loop }`
  - `loss_reasons`: `[Option<&'static str>; 2]`
  - `surviving_treasures`: `[usize; 2]` — exact count of battlefield
    `ObjectKind::Token` permanents with subtype `Treasure` controlled by each seat
    at game end (including animated Treasure tokens; excluding non-token cards like
    `Treasure Vault`)
  - `revealed_upgrades`: `[Vec<pitfight::RevealedUpgrade>; 2]` — `{ slot, kind, chosen_name }` for
    each face-up Upgrade at game end (previously revealed or revealed during this
    Fight), never exposing unrevealed Upgrades
  - `final_poison`: `[u32; 2]` — each seat's poison counter total at game end
- **`pitfight::CardPool`**, **`pitfight::pool()`**, and **`pitfight::pool_names()`**:
  `CardPool::crucible()` (and `Default`) returns the static 250-card Crucible
  pool backed by `pool.tsv`; `pool()` and `pool_names()` read from that same
  static table. `CardPool` exposes `cards()`, `resolve(&str)`,
  `is_face_name(&str)`, `len()`, and `is_empty()`. `PoolCard` derives its face
  names from `CardDefinition` (`Split`, `Adventure`, `Omen`, `Prepared`, and
  two-faced `back_face`).
- **`pitfight::submitted_slots(&env, viewer)`** maps visible JSON object
  IDs (`card.id`, `permanent.id`, `stack_object.card.id`, or
  `sideboard_card.candidate_id`) to the corresponding
  `pitfight::Slot { seat, section, index }` (`Hand`, `Sideboard`, `Basic`, or
  `Upgrade`). Sideboard indices follow canonical catalog name order. Other
  indices follow submission order (with starting basics ordered before hand
  cards when a custom pool includes a basic land). The map omits tokens,
  copies, hidden opponent cards, face-down aliases, and an opponent's
  unrevealed Upgrade.

Turn counts, life totals, and `state_digest()` are read directly from `Env`.

## Rules contract and sources

Primary sources:

- **CubeCobra Crucible Primer** (`https://cubecobra.com/cube/about/auto?view=primer`):
  Setup, Build, Battle, Round Cards, Upgrades, Rules FAQ, Extra Terminology, Optional Mods.
- **pitfightmtg.com** (`https://pitfightmtg.com/`): `quick-overview.md`, `game-pieces.md`,
  `phases/build.md`, `phases/battle.md`, `phases/reward.md`, `faq.md`.
- **Comprehensive Rules** (pinned `managym` CR edition): CR 103.2b, 103.4, 103.6,
  103.8a, 104.3a, 104.4, 106.1b, 108.2a, 114.4, 116.2g, 116.2j, 121.4, 122.1,
  205.2a, 315, 400.11, 402.2, 408, 514.1, 613.11, 702.106, 702.139, 704.5b–c,
  708.9, 905.4a.

`managym::pitfight` follows pitfightmtg.com except where the resolved differences
below say otherwise (Companion legality).

Inside a Fight, `managym` enforces:

- **Card pool:** defaults to the pinned 250-card Crucible pool (`CardPool::crucible()`); hosts may pass any non-empty `CardPool` from Managym's supported non-Conspiracy catalog (resolved via `CardSets::key_by_oracle_id` / `CardSets::oracle_id_by_key`).
- **Starting life:** `10` (CR 103.4 override).
- **Starting battlefield:** each seat's 3 chosen basic lands (`Plains`, `Island`,
  `Swamp`, `Mountain`, `Forest`; repeats allowed) plus carried-over `treasures` as
  untapped `token.treasure` tokens, placed without entry events, ETB triggers, or
  prior-round counters/effects.
- **Starting hand and library:** exact submitted `hand` (`stage` cards; 3 in Round 1
  / Stage 3) and an empty library (0 cards). London mulligans are skipped.
- **Pregame choices:** real `OpeningHands` Companion reveal (CR 103.2b) and
  opening-hand actions (Leylines, Chancellors, `Providence`, CR 103.6) in turn order
  (seat 0 first).
- **Empty library without deck-out loss:** drawing from an empty library draws
  nothing and does not trigger CR 704.5b loss. Cards later placed into a library
  stay there and are drawn normally. Ordinary Magic games still lose under CR 704.5b.
- **Maximum hand size:** starts at `stage` (CR 402.2 / CR 514.1) and composes with
  in-game `MaxHandSize` continuous effects in timestamp order (CR 613.11).
- **Carried poison:** `0..=9` starting poison counters attached during the Fight
  (enabling checks such as Corrupted on `Bring the Ending`; CR 704.5c loss still
  applies at `>= 10`).
- **Sideboard:** unused pool cards live outside the game (`Player.sideboard`, CR
  400.11) for Wishes (`Living Wish`, `Cunning Wish`) and Companions (`Jegantha`,
  `Kaheera`, `Lurrus`, `Obosh`, `Umori`, `Zirda`).
- Base Upgrades follow the engine's [Hidden Agenda rules](../../../docs/engine.md#conspiracies-and-hidden-agenda).
  Only the owner sees a face-down Upgrade and can turn it face up at priority
  (CR 315.7, 116.2j, 702.106c, 905.4a). Its ability takes effect immediately.
  Pitfight sets `FormatRules.reveal_command_at_end = false` so unrevealed
  Upgrades stay hidden after the Fight.
- **Visibility and concession:** defaults to closed decklists (`DecklistDisclosure::Closed`); hosts may opt into open decklists (`DecklistDisclosure::Open`), which exposes each seat's submitted `main` (`hand` + 3 basics) and `sideboard` as card multisets while keeping face-down Upgrades and unrevealed object identities hidden. No concede action is offered.

### Resolved Primer vs pitfightmtg.com differences

1. **Maximum hand size across stages:** The CubeCobra Crucible Primer fixes base
   hand size at 3 (raised by `The Vanquisher`), while pitfightmtg.com sets
   starting hand size to `stage` without separately stating max hand size.
   **Resolution:** base maximum hand size equals `stage`, modifiable in-game by
   continuous `MaxHandSize` effects.
2. **Upgrades and poison visibility:** The Primer counts Upgrades applied to cards
   the opponent submitted; pitfightmtg.com counts only *revealed* Upgrades and
   keeps unrevealed Upgrades hidden. **Resolution:** unrevealed Upgrades stay face
   down and inactive until turned face up via special action, remain hidden at
   game end (unlike CR 702.106e conspiracy reveals and CR 708.9 battlefield
   reveals), and `pitfight::FightResult.revealed_upgrades` returns only face-up
   Upgrades.
3. **5-Treasure cap timing:** The Primer exiles excess Treasures before wrap-up while
   pitfightmtg.com keeps up to 5 after a fight. **Resolution:** Fight returns exact
   `surviving_treasures` on each battlefield at terminal state; the host enforces
   the 5-Treasure cap and +1 wrap-up grant.
4. **Companion legality:** pitfightmtg.com's Build UI does not check companion
   conditions. **Resolution:** `managym` enforces CR 103.2b / CR 702.139a against
   the seat's starting deck (`hand` + 3 basic lands).

## Scope boundary

| Layer | Owns |
| --- | --- |
| **Fight (`managym::pitfight`)** | Pool validation, Fight starting state, pregame choices, legal decisions, hidden-information privacy, deterministic replay, terminal result (`outcome`, `loss_reasons`, `surviving_treasures`, `revealed_upgrades`, `final_poison`). |
| **Host bookkeeping (outside `managym`)** | Draft phase, pack dealing, Treasure rerolls, pool tracking, cross-seat table uniqueness, pairings, Finals / Ghost / Sudden Death, play/draw ordering (`builds[0]` goes first), mapping `Draw` to double-loss, computing post-Fight poison (`1 + revealed opponent upgrades`), enforcing the 5-Treasure cap and +1 wrap-up Treasure. |
| **Optional mods (excluded)** | Vanguards, Constructed 100-card battlers, extra Upgrades / stickers, Faster Pace, High Skill & Minimal Shuffling, "Drawing a card creates a Treasure", "Add a Library". |

## Validation, privacy, and replay

`CardPool::new`, `SeatBuild::admit_with`, and `Fight::setup_with` (plus the
default `admit` / `setup` methods) treat all inputs as untrusted and return
`Err(AgentError)` without panicking when:

- a custom pool is empty (`"Pitfight card pool must not be empty"`) or contains
  an unknown, unsupported, Conspiracy, or back-face-only entry
  (`"unsupported Pitfight pool card: <entry>"`)
- `stage` is outside `3..=7` (`"Pitfight stage must be 3 through 7"`)
- `hand.len() != stage`
- `poison >= 10`
- any `hand` or `sideboard` card is missing from the active `CardPool` or
  unsupported (`"unknown Pitfight card: <entry>"`)
- any card appears more than once across a seat's `hand` + `sideboard` (singleton
  enforced per seat under every pool; cross-seat draft uniqueness belongs to
  the host)
- any `pitfight::Upgrade.chosen_name` is not a legal single card/face name in
  the active `CardPool`

**Viewer privacy:**

- In **`DecklistDisclosure::Closed`** (default), every per-viewer surface
  (`Observation`, `DecisionView`, text observation, `PolicyInput` for both
  `card_frames=false` and `card_frames=true`, `submitted_slots`, and
  `build_list`) hides the opponent's hand, sideboard, and face-down Upgrades
  (including chosen names).
- In **`DecklistDisclosure::Open`**, both viewers may inspect each seat's
  submitted `main` (`hand` + 3 basic lands) and `sideboard` card multisets via
  `pitfight::build_list` and standard `Observation` decklist counts
  (`main_counts`, `unseen_counts`, `sideboard_counts`,
  `remaining_sideboard_counts`). Because a Pitfight main deck is the starting
  hand plus three basics, open mode reveals the opponent's whole starting hand
  as a multiset.
- **Private in both modes:** face-down Upgrades and their chosen names,
  unrevealed opponent hand/sideboard object identities, and hand submission
  order remain hidden across `Observation`, `DecisionView`, text observation,
  `PolicyInput` (`card_frames=false/true`), `build_list`, `submitted_slots`,
  and `FightResult` through terminal state (`reveal_command_at_end == false`).
  A seat sees its own face-down Upgrades and chosen names; once turned face up,
  an Upgrade is visible to both viewers.
  [World sampling](../../../docs/engine.md#conspiracies-and-hidden-agenda)
  rejects a viewer while any opposing Upgrade remains hidden — even in open
  mode and at game end.

**Replay:** Pitfight uses `GameSnapshot::to_replay_json` and
`GameSnapshot::from_replay_json` (`managym-snapshot-v1`), serializing the format
start under an optional `format` key, starting Upgrades under
`PlayerConfig.command`, and `DecklistDisclosure` under
`player_configs[].disclosure` (omitted when open, `"closed"` when closed;
`FormatRules.reveal_command_at_end` defaults to `false` and is omitted when
false). No snapshot schema change is needed for custom pools or open visibility:
`GameSnapshot::from_replay_json` restores custom-pool and open Fights directly
from the admitted cards in the snapshot without needing a `CardPool`. The
trusted replay includes private builds and submitted hand order so that visible
card IDs reproduce on later casts. Only share viewer projections with players.
Ordinary Magic replays omit `format` and `command` and round-trip byte-for-byte
within the same catalog. Readers that predate the optional `format` key reject
Pitfight replays.

### Snapshot compatibility

For `managym-snapshot-v1`, check where the starting Upgrades are stored.
Both builds can report version 0.4.0.

| Saved setup | Reader with Conspiracy cards |
| --- | --- |
| No Upgrades | Loads and verifies |
| `player_configs[].command` with printed names | Loads and verifies |
| `format.seats[].command` with synthetic emblem keys | Rejected as an unknown seat field. Use the writing build to verify or resume the snapshot. |

The last line of [pitfight_legacy.jsonl](../../tests/fixtures/pitfight_legacy.jsonl)
is the terminal Carryover battle from main `776c884c9` (seed 7). Moving its
two command lists to the players, replacing emblem keys with printed names
and recomputing the input checksum gives `snapshot state_digest mismatch`.
The state digest covers the starting format and object definitions. An
emblem contributes copied characteristics, while a physical Conspiracy
contributes its card identity and chosen name.

All 37 saved action indices still produce a seat 0 win with Muzzio’s
Preparations revealed and Immediate Action hidden. The saved digest starts
with `9a2adfc54df574c2` and the new one with `18fc63391a63f262`. Replacing the
saved digest would discard the check that the original state was restored.
Run `cargo test --manifest-path managym/Cargo.toml -p managym --test pitfight_tests legacy_pitfight`
to exercise both the old inputs and the new verified replay.

## Consumer handoff

- **WebAssembly** — Use the standalone `managym-pitfight-wasm` WebAssembly and
  TypeScript package ([`pitfight/README.md`](../../../pitfight/README.md)),
  which wraps `managym::pitfight` with `default-features = false`, Scryfall
  printing UUID resolution, per-viewer `visibleInstances` projection via
  `pitfight::submitted_slots`, and a self-contained npm/static archive.
- **Academy** uses [private bindings](../python/pitfight_bindings.rs) for
  presets, build validation, setup and results. Both presets are public.
  Play and Replay show the battle from the person's seat. See
  [Play a Pitfight battle](../../../docs/academy.md#play-a-pitfight-battle).
