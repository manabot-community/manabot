# Crucible headless 1v1 Fight

`managym::crucible` (`#[doc(hidden)]`) is an isolated, in-process Rust entry point
for playing a single 1v1 **Crucible** Fight on top of `managym::Env`. It sets up a
closed-decklist `GameSetup` from two host-submitted builds, drives real `managym`
game state, legal decisions, forced-choice skipping, viewer-safe observations and
`PolicyInput`s, and deterministic `GameSnapshot` replay, then reads the terminal
result and carryover values for the next round.

The embedding API is internal to Rust. Ordinary games omit the format from
replay and state digests.

The host can submit hidden and previously revealed Upgrades. The example
uses both in the Stage 4 scenario.

## Run the headless example

Default Round 1 (Stage 3, 3-card hands, no carryover):

```bash
cargo run --manifest-path managym/Cargo.toml --example crucible_fight
```

Carryover scenario (Stage 4, 4-card hands, Treasures, poison and Upgrades):

```bash
cargo run --manifest-path managym/Cargo.toml --example crucible_fight -- --scenario carryover
```

Representative output (Round 1):

```text
scenario: round1 (stage=3)
seat 0 view: life=10 poison=0 hand=3 opp_hand=3 (hidden)
seat 1 view: life=10 poison=0 hand=3 opp_hand=3 (hidden)
terminal: Winner(0)
loss_reasons: [None, Some("life_total")]
surviving_treasures: [1, 0]
final_poison: [0, 0]
revealed_upgrades: [[], []]
replay: ok (state_digest matched live)
```

In the carryover example, seat 0 wins with surviving Treasures `[0, 1]`
and poison `[3, 1]`. The result shows Muzzio’s Preparations on Goldspan
Dragon. The opposing Upgrade stays hidden.

Replay JSON contains both private builds and belongs only on the host.
The example stops with an error after 512 decisions.
With no empty-library loss, two policies can keep declining attacks indefinitely.
If neither seat can act, even with forced-choice skipping enabled, the engine
offers a legal priority pass after four turn changes without input. Passing
resumes normal play. Set a host decision limit and keep it separate from a
rules draw.

## Embed a Fight in Rust

An embedding host builds a `CrucibleFight` with `builds` in turn order (`builds[0]`
plays first), converts it into a `GameSetup`, drives `managym::Env` directly, and
reads `CrucibleFightResult` once `env.is_game_over()` is true:

```rust
use managym::{
    agent::{GameSnapshot, heuristic::Heuristic},
    crucible::{
        BasicLand, CrucibleFight, CrucibleFightResult, CrucibleSeatBuild,
    },
    Env,
};

let fight = CrucibleFight {
    stage: 3,
    builds: [
        CrucibleSeatBuild {
            hand: vec![
                "Bonecrusher Giant".into(),
                "Lightning Bolt".into(),
                "Boros Charm".into(),
            ],
            basics: [BasicLand::Mountain, BasicLand::Mountain, BasicLand::Plains],
            sideboard: vec![
                "Jegantha, the Wellspring".into(),
                "Swords to Plowshares".into(),
            ],
            treasures: 0,
            poison: 0,
            upgrades: vec![],
        },
        CrucibleSeatBuild {
            hand: vec![
                "Mantis Rider".into(),
                "Counterspell".into(),
                "Bring the Ending".into(),
            ],
            basics: [BasicLand::Island, BasicLand::Plains, BasicLand::Mountain],
            sideboard: vec!["Dovin's Veto".into()],
            treasures: 1,
            poison: 2,
            upgrades: vec![],
        },
    ],
};

let setup = fight.setup()?;
let mut env = Env::new(7, true, false);
env.reset(setup)?;

let mut heuristics = [Heuristic::default(), Heuristic::default()];
for _ in 0..512 {
    if env.is_game_over() {
        break;
    }
    let seat = env.current_agent_index().expect("active chooser");
    let view = env.decision_view(seat)?;
    let action = heuristics[seat].select_action(&view, None)?;
    env.step(action as i64)?;
}

let Some(result) = CrucibleFightResult::read(&env) else {
    return Err("Fight decision limit reached".into());
};
let replay_json = env.snapshot()?.to_replay_json()?;
let replayed = GameSnapshot::from_replay_json(&replay_json)?;
assert_eq!(replayed.state_digest(), env.state_digest()?);
```

### Card and Upgrade identifiers

- **`hand` and `sideboard`** entries identify cards in the pinned 250-card pool
  (`pool.tsv`, byte-identical to `.lf/wave/coverage/targets/crucible.tsv`). Each
  entry may be the card's pinned Scryfall Oracle ID, its `managym` catalog name
  (`"Bonecrusher Giant"`, `"Consign // Oblivion"`), or its Scryfall pool name
  (`"Bonecrusher Giant // Stomp"`). All three resolve to the same pinned Oracle
  identity for validation and duplicate detection.
- **`CrucibleSeatBuild.upgrades`** accepts a list of `CrucibleUpgrade` values.
  Set `kind` to `UpgradeKind::BragosFavor`, `ImmediateAction`,
  `MuzziosPreparations` or `UnexpectedPotential`. Set `revealed` to true for
  an Upgrade that is already public. A visible Upgrade carries its chosen
  name in the display label, such as `Immediate Action (Great Sable Stag)`.
- **`CrucibleUpgrade.chosen_name`** names a single card face from the pinned pool
  per CR 201.4f (`"Bonecrusher Giant"`, `"Stomp"`, `"Consign"`, `"Oblivion"`),
  matching `NameVocabulary` and `SourceRelation::ChosenName`. Combined `"A // B"`
  strings are rejected so an Upgrade never silently fails to match spells or
  permanents.
- **`CrucibleFightResult`** carries only post-Fight facts the host cannot read
  directly from `Env`:
  - `outcome`: `CrucibleOutcome::Winner(seat)` or `CrucibleOutcome::Draw { mandatory_loop }`
  - `loss_reasons`: `[Option<&'static str>; 2]`
  - `surviving_treasures`: `[usize; 2]` — exact count of battlefield
    `ObjectKind::Token` permanents with subtype `Treasure` controlled by each seat
    at game end (including animated Treasure tokens; excluding non-token cards like
    `Treasure Vault`)
  - `revealed_upgrades`: `[Vec<RevealedUpgrade>; 2]` — `{ kind, chosen_name }` for
    each face-up Upgrade at game end (previously revealed or revealed during this
    Fight), never exposing unrevealed Upgrades
  - `final_poison`: `[u32; 2]` — each seat's poison counter total at game end

Turn counts, life totals, and `state_digest()` are read directly from `Env`.

## Rules contract and sources

Primary sources:

- **CubeCobra Crucible Primer** (`https://cubecobra.com/cube/about/auto?view=primer`):
  Setup, Build, Battle, Round Cards, Upgrades, Rules FAQ, Extra Terminology, Optional Mods.
- **Pitfight** (`https://pitfightmtg.com/`): `quick-overview.md`, `game-pieces.md`,
  `phases/build.md`, `phases/battle.md`, `phases/reward.md`, `faq.md`.
- **Comprehensive Rules** (pinned `managym` CR edition): CR 103.2b, 103.4, 103.6,
  103.8a, 104.3a, 104.4, 108.2a, 114.4, 116.2g, 121.4, 122.1, 313, 400.11, 402.2,
  408, 514.1, 613.11, 702.106, 702.139, 704.5b–c, 708.9.

Inside a Fight, `managym` enforces:

- **Pinned 250-card pool:** resolved by Oracle ID via `CardSets::key_by_oracle_id`.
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
- **Base Upgrades:** the four Hidden Agenda Conspiracies (`Brago's Favor`,
  `Muzzio's Preparations`, `Immediate Action`, `Unexpected Potential`) start in
  `ZoneType::Command` with their `chosen_name`. Face-down Upgrades (`revealed: false`)
  are inactive and visible only to their owner; turning one face up is a zero-cost
  special action at priority (CR 116.2g, CR 702.106a) that does not use the stack,
  retains priority, and activates its ability immediately.
- **Visibility and concession:** closed decklists (`DecklistDisclosure::Closed`);
  no concede action is offered.

### Resolved Primer vs Pitfight differences

1. **Maximum hand size across stages:** The CubeCobra Primer fixes base hand size at
   3 (raised by `The Vanquisher`), while Pitfight sets starting hand size to `stage`
   without separately stating max hand size. **Resolution:** base maximum hand size
   equals `stage`, modifiable in-game by continuous `MaxHandSize` effects.
2. **Upgrades and poison visibility:** The Primer counts Upgrades applied to cards
   the opponent submitted; Pitfight counts only *revealed* Upgrades and keeps
   unrevealed Upgrades hidden. **Resolution:** unrevealed Upgrades stay face down and
   inactive until turned face up via special action, remain hidden at game end (unlike
   CR 708.9 battlefield reveals), and `CrucibleFightResult.revealed_upgrades` returns
   only face-up Upgrades.
3. **5-Treasure cap timing:** The Primer exiles excess Treasures before wrap-up while
   Pitfight keeps up to 5 after a fight. **Resolution:** Fight returns exact
   `surviving_treasures` on each battlefield at terminal state; the host enforces
   the 5-Treasure cap and +1 wrap-up grant.
4. **Companion legality:** Pitfight's Build UI does not check companion conditions.
   **Resolution:** `managym` enforces CR 103.2b / CR 702.139a against the seat's
   starting deck (`hand` + 3 basic lands).

## Scope boundary

| Layer | Owns |
| --- | --- |
| **Fight (`managym::crucible`)** | Pool validation, Fight starting state, pregame choices, legal decisions, hidden-information privacy, deterministic replay, terminal result (`outcome`, `loss_reasons`, `surviving_treasures`, `revealed_upgrades`, `final_poison`). |
| **Host bookkeeping (outside `managym`)** | Draft phase, pack dealing, Treasure rerolls, pool tracking, cross-seat table uniqueness, pairings, Finals / Ghost / Sudden Death, play/draw ordering (`builds[0]` goes first), mapping `Draw` to double-loss, computing post-Fight poison (`1 + revealed opponent upgrades`), enforcing the 5-Treasure cap and +1 wrap-up Treasure. |
| **Optional mods (excluded)** | Vanguards, Constructed 100-card battlers, extra Upgrades / stickers, Faster Pace, High Skill & Minimal Shuffling, "Drawing a card creates a Treasure", "Add a Library". |

## Validation, privacy, and replay

`CrucibleFight::setup()` treats all inputs as untrusted and returns `Err(AgentError)`
without panicking when:

- `stage` is outside `3..=7`
- `hand.len() != stage`
- `poison >= 10`
- any `hand` or `sideboard` card is missing from the pinned 250-card pool or unsupported
- any card appears more than once across a seat's `hand` + `sideboard` (singleton
  enforced per seat; cross-seat draft uniqueness belongs to the host)
- any `CrucibleUpgrade.chosen_name` is not a legal single card/face name in the
  pinned pool

**Viewer privacy:** Every per-viewer surface (`Observation`, `DecisionView`, text
observation, and `PolicyInput` for both `card_frames=false` and `card_frames=true`)
hides the opponent's hand, sideboard, and face-down Upgrades (including chosen names).
A seat sees its own face-down Upgrades and chosen names; once turned face up, an
Upgrade is visible to both viewers.

**Replay:** Crucible Fights reuse `GameSnapshot::to_replay_json` and
`GameSnapshot::from_replay_json` (`managym-snapshot-v1`), serializing the format
start under an optional `format` key. The trusted replay includes private builds
and submitted hand order so that visible card IDs reproduce on later casts.
Only share viewer projections with players. Ordinary Magic replays omit `format`
and round-trip byte-for-byte within the same catalog. Older readers reject
Crucible replays.

## Known gaps

- **Upgrades modeled as emblems:** Base Upgrades ride `ObjectKind::Emblem` (CR 114)
  with Hidden Agenda face-down gating and `Action::TurnFaceUp` (CR 702.106a) rather
  than `CardType::Conspiracy` (CR 313). Modeling them as Conspiracies requires
  expanding the frozen 0.4.x card-type vocabulary.
- **`Unexpected Potential` mana spending:** Implemented with `SpendAnyManaToCast`
  (`ManaSpending::AnyType`) rather than `AnyColor`. Across all 250 cards in the
  pinned Crucible pool there are zero `{C}` casting costs, so behavior is identical
  within the format while keeping the frozen 0.4.x vocabulary unchanged.
