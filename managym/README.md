# managym

The deterministic Magic: The Gathering rules engine and training environment
behind Manabot. Rust, with PyO3 bindings consumed by `manabot` (the agent).
Install the `managym` distribution for `import managym` without the training
stack. `manabot` depends on the exact same version. Rust sources stay in this directory. Start with the
[Python installation example](https://github.com/manabot-community/manabot/blob/main/docs/engine-python.md).
Both `Env` and `VectorEnv` accept `player_policies=("agent", "heuristic")`:
each native seat can use an external agent, random play or the built-in
heuristic, without installing `manabot`. See
[per-seat players](https://github.com/manabot-community/manabot/blob/main/docs/engine.md#per-seat-players).

## Recording, statistics and diagnostics

```python
capture = ScalarCapture(seed=7, games_path=Path("games.jsonl"))
capture.reset(game, players)
while not game.is_game_over():
    capture.step(game, choose(game), annotation={"value": 0.31})
capture.close()
```

`managym.recording` writes one small row per finished game: seed, setups,
actions and state digests. That one record is what `managym academy replay
games.jsonl` steps through, what `managym.statistics.reduce` computes card
performance, behaviour rates and your own reducers from, and what
`managym.export_arena` turns into an Arena-style log that outlives the engine
version. `record_fraction` samples games; a `journal_path` writes the same
record durably around every native call, for a call that may never return.
`managym.diagnostics` marks the phases of your loop and leaves the phase,
stacks and games in progress when one stalls.

Give the capture `statistics_path=Path("statistics/worker.jsonl")` for native
per-game card counts on every game, independent of record sampling. Read them
with `read_statistics` and `CardPerformance.from_statistics`. Low-level callers
can enable/read/drain counters directly on the Env.

All of it works without manabot, Torch or Etude. Records and statistics hold
hidden information: keep them private; Academy shows each viewer only what
that seat could see. See the
[engine guide](https://github.com/manabot-community/manabot/blob/main/docs/engine-python.md#record-games)
for options, costs, interrupted games and replay.

Decision memory is also opt-in: construct `Env` or `VectorEnv` with
`decision_memory=True` to retain past decisions. Disabling capture
leaves empty logs. `decision_memory_include_own=True` enables
both capture and own-seat records. Search clones retain the existing log without
recording hypothetical choices. Saved diagnostic inputs retain the setting;
older inputs with no setting keep their original enabled behavior on replay.
An opponent's recorded priority pass can disclose that the engine offered a
decision, which depends on private legality. The internal public fact log
records both explicit and automatic passes for consumers that need public
history.

## Play in the browser

The distribution includes Academy, a browser table for playing a game against
the engine's built-in opponents and stepping through recorded games:

```bash
uv venv --python 3.13
uv pip install --python .venv/bin/python --only-binary :all: 'managym[academy]'
uv run --no-project managym academy
```

This starts a local server and opens `http://127.0.0.1:8000`; Ctrl-C stops it.
It needs CPython 3.12 or 3.13 and nothing else: no manabot, Torch, Node or
Rust. Opening `/` resumes your unfinished game at its pending decision, or
opens setup when none is in progress. Finished and unfinished games are listed
under **History** (`/games`), with **Replay** on every row and **Resume** on
unfinished played games. `uv run --no-project python -m managym.academy` is the
same command, and `uv run --no-project managym academy --help` lists the port,
host and storage options. Cards show their Scryfall art with no extra step: the
server fetches each image the first time it is shown and keeps it in
`~/.cache/managym/card-art`; `ACADEMY_CARD_ART=off` turns that off
([card art](https://github.com/manabot-community/manabot/blob/main/docs/academy.md#card-art)).
Installing `manabot` in the same environment adds trained opponents.
The [Academy guide](https://github.com/manabot-community/manabot/blob/main/docs/academy.md#running-academy)
covers playing, replays, trained bots and launch troubleshooting.

### Start a game with your chosen decks

```bash
uv run --no-project managym academy play --deck ur_lessons --opponent-deck ./my-deck.txt \
    --opponent search --sims 64 --seed 7
```

The browser opens already in that game: UR Lessons against the decklist in
`my-deck.txt`, played by Search 64, with deal seed 7. Each deck is a bundled
deck name or a decklist file; `--opponent` is `search`, `random`, `passive`
or a registered policy alias/identity. A rejected decklist or unknown deck stops the command
with the reason before anything opens.
Bundled names take precedence over same-named files; use `./ur_lessons` to
select a file named `ur_lessons`.

The same choices are in the browser. On the setup screen (`/` or **New game**
from a board), expand **Browse decks and cards** and assign a bundled deck to
each native seat. Choose an opponent such as **Search 64**, then click
**Start**.

For your own lists, expand **Import decklist files** and check **Use imported
decks for the next game**. Upload or paste both decks, one `count card name`
per line, with optional `Main` and `Sideboard` headings. Click **Check decklists**,
fix any reported issues, and select **Start**. Imported decks use the
development format and supported cards. Registered policies check the complete
setup, including imported lists, against their own admission requirements. See the
[play guide](https://github.com/manabot-community/manabot/blob/main/docs/academy.md#play-a-game).

When a game finishes, **Rematch**, **Swap sides** and **Deal new decks** (for
deck pools) carry forward the setup of the game just played. Closing the tab or
restarting the server never ends an unfinished game: opening `/` or pressing
**Resume** in **History** rebuilds it from its stored record at the pending
decision. See
[rematch, swap sides and resuming](https://github.com/manabot-community/manabot/blob/main/docs/academy.md#rematch-swap-sides-and-resuming).

### Play against your own policy

Academy loads external bots without importing your training framework or Torch.
Pass a Python file, a saved `PolicySpec` JSON, or a `managym.bots` entry point:

```bash
# Plain (obs) -> int | probabilities function, or a managym.policy.Policy object
uv run --no-project managym play --opponent ./my_bot.py:choose --decklists closed

# Saved PolicySpec JSON (e.g. {"provider": "manabot", "artifact": ".../iter-0010.safetensors"})
uv run --no-project managym play --opponent ./iter-0010.policy.json --decklists closed

# Pit two policies against each other in Watch, or list discovered policies
uv run --no-project managym watch --bot1 ./my_bot.py:choose --bot2 heuristic
uv run --no-project managym opponents
```

When you pass a `.py` file without `:attr`, Academy looks for `policy` or `choose`
at module scope. For stateful/recurrent bots, probability/value outputs, or
custom model architectures, implement `managym.policy.Policy`
(`describe`, `admit`, `load -> PolicySession`) or register a provider under the
`managym.bots` entry-point group. From Python, pass a live policy directly to
`managym.academy.launch.serve(policies={"my-bot": policy})` or
`managym.academy.launch.play(opponent=policy)`. See
[independent Python policies](https://github.com/manabot-community/manabot/blob/main/docs/academy.md#independent-python-policies)
for the full contract.

### Watch a recorded game

```bash
uv run --no-project managym academy replay games.jsonl
uv run --no-project managym academy replay .runs/demo/games --game 3
```

Any game managym recorded opens with only `managym` installed: one your own
loop wrote through `managym.recording`, a training run's `games/` directory
(a recipe config's `record_games`) or an evaluation's. The browser opens in
**Replay** at the first recorded choice or this tab's saved position; use
**Next**, **Previous** or **Play** to follow choices, consequences and the
result. Each choice shows the probabilities, value and update the chooser
recorded, and **not retained** for what it did not. `--game` is the game's
position, counted from 0, or the start of its digest; run the command without
it to list the games. In the browser, the same is **Open a game file** under
**History** (`/games`).

Academy plays the recorded actions through the engine again and checks the
recorded state digest before every decision, without running the original
players or loading their checkpoints. A game cut off part-way, or one this
build does not reproduce, opens up to its last verified decision and says
where and why it stops. A game from another world is refused with the managym
version that recorded it. `managym academy replay <recording-id>` reopens any
saved game from **History**, finished or unfinished.

Evaluation command traces (`traces/<cell-id>.commands.jsonl.gz`) and exported
training games written by earlier releases still open; those two are verified
by manabot, installed at the same release version. The
[replay guide](https://github.com/manabot-community/manabot/blob/main/docs/academy.md#open-a-replay-directly)
covers selection and troubleshooting.

### Launch from Python

```python
from pathlib import Path

from managym.academy.launch import serve

with serve(port=0) as academy:
    game = academy.new_game(deck="ur_lessons", opponent_deck=Path("my-deck.txt"), seed=7)
    replay = academy.replay(Path("out/traces/c41.commands.jsonl.gz"), game=3)
    academy.open(game.url)
    academy.wait()  # until Ctrl-C; leaving the block stops the server
```

`serve` opens no browser; call `academy.open()` to open the bare table.
`game.url` and replay URLs open in any browser that can reach the server.
Failures raise `AcademyLaunchError` with a `code`. See
[Launch from Python](https://github.com/manabot-community/manabot/blob/main/docs/academy.md#launch-from-python).

Use `managym.format.Limited()` with `pools=` / `pool=` for a known pool, and
`managym.format.BoosterCollation.of_set(set_code, arena=...)` to open seeded
paper or Arena booster packs (`open_packs`) and sealed pools (`open_sealed`).
For sets with a checked-in [collation](cards/src/collation/),
`Limited.of_boosters` reads booster membership from it:
`["fra"]` includes all 285 main-set cards and 10 Special Guests, `["fdn"]`
includes Foundations and its Special Guests, `["tla"]` includes Avatar and its
TLE Source Material cards, and `["hob"]` includes all 193 Hobbit Play Booster
cards. Use `Limited(cards)` with a verified card list for sets without a booster
index. `Constructed.of_sets(["tla"])` uses supported TLA printings with
Constructed copy and sideboard limits.
The [deck-building guide](../docs/deck-building.md) shows how to open packs,
check a named deck, and compute legal picks for a batch.

[Engine development principles](PRINCIPLES.md) records the lessons from
Allies–Lessons, Elemental and TLA: shared rule ownership, preserved choices and
timing, trustworthy learning evidence, and measured runtime/search performance.

## Architecture

managym is Manabot's authoritative world: match execution, semantic
Commands, viewer Observations, deterministic replay, exact forks, and the
meaning and materialization of possible worlds. The cross-package contracts
are in the [README](../README.md#contracts-the-code-enforces).

1. **`src/agent/`**: RL-facing API (`Env`, action spaces, observations)
2. **`src/flow/`**: Game progression (turns, priority, combat)
3. **`state/`**: the `managym-state` crate — rules vocabulary, interned symbols
   (`symbol.rs`), compiled predicates (`predicate.rs`), game-state types (cards,
   zones, mana, effects, dungeons) and `CardSets`, re-exported here as
   `managym::state`; **`src/state/`** adds players, decks and the canonical
   match-state hash
4. **`cards/`** holds first-printing authoring JSON files in `data/<set>.json`,
   plus `data/tokens.json`, `data/emblems.json`, `data/meld_results.json`, and
   `data/dungeons.json`. At build time, `cards/build.rs` validates every file
   and compiles compact binary catalog blobs (`OUT_DIR/cards.bin`,
   `tokens.bin`, `emblems.bin`, `meld_results.bin`, `dungeons.bin`) embedded via
   `include_bytes!` and decoded once into `OnceLock`. `managym-cards` exports
   the link-time `managym_card_sets() -> CardSets` provider alongside
   `src/printings/` and `src/collation/`. The engine's `ContentPack` reads the
   definitions and printing indexes through that provider.
   **`src/cards/`** also holds rules fixtures, authored setups, pool support and
   learning tokens
5. **`src/compiler/`**: Definition lowering (`lower.rs`) and dependency
   analysis (`deps.rs`, `facts.rs`), run once per row by
   `ContentPack::register` to normalize keyword triggers, reject
   runtime-only ops, and precompute per-face `CompiledFace` bitmasks,
   cast-completion predicates, and nonmodal spell and trigger clause counts
6. **`src/format/`**: Format construction rules, card selection, and pack
   collation; `mod.rs` owns the card axis and shared rule, `limited.rs`
   provides `CardPool`, `Limited` and `LimitedBuild`, `constructed.rs` provides
   `Constructed`, and `collation.rs` provides `BoosterCollation`
7. **`src/pitfight/`**: Isolated internal (`#[doc(hidden)]`) headless 1v1
   Pitfight setup and result reader over `Env`, defaulting to the pinned
   250-card Crucible pool and closed decklists with optional custom catalog
   pools and open build visibility (`examples/pitfight.rs`; see
   [the Pitfight guide](src/pitfight/README.md))
8. **`src/infra/`**: Logging and profiler infrastructure
9. **`src/extension.rs`** (root `Cargo.toml`): the `managym` crate (`cdylib` +
   `rlib`), binaries, examples and integration tests that re-export `managym-engine`
   and link `managym-cards`. The `python` feature builds the extension and
   private policy input in place from **`src/python/`** and **`src/policy_input/`**.
   This preserves wheel source paths under `managym/src/`. PyO3 classes and
   methods on engine-owned types stay in the engine behind its `python`
   feature, including **`src/python/deck_bindings.rs`**.

Each card is a JSON object sorted by `key` in the file of its first printing's
set under `cards/data/<set>.json`, compiled at build time into the engine's own
`CardDefinition` (key, Scryfall id and `PrintedCharacteristics`) in its rules
types (`Effect`, `TriggeredAbility`, `ObjectClause`, `TargetSpec`, …). Tokens are not
cards: each is a `TokenDefinition` in `cards/data/tokens.json` with the same
`PrintedCharacteristics`, keyed `token.*` and created by that key, with a
Scryfall id unless it has no printing. Emblems live in `cards/data/emblems.json`
(`emblem.*`), meld results live in `cards/data/meld_results.json` (supplied
through `CardSets.meld_results`), dungeons live in `cards/data/dungeons.json`
(supplied through `CardSets.dungeons`, validated at build time and kept outside
`content_digest` on `0.4.x`), and rules fixtures live in
`src/cards/fixtures.rs`.
`ContentPack` registers every catalog row as an `ObjectDefinition` paired with
its `DefinitionKind` (`Card`, `BackFace`, `TokenBackFace`, `MeldResult`, `Token`,
`Emblem`), `CardLayout`, `fixture` flag, and precomputed `CompiledFace` metadata.
A `Transforming` or `Modal` layout names its back row, which links back through
`front_of_back`. `Single`, `Split` and `Adventure` use one row. Read a row with
`row(id)` or iterate `rows()`.
Pool admission, state edits and Python consumers use this classification.

At registration, `compiler::lower` adds Ward, Vanishing and Fading triggers
to `row.definition.printed`. Objects execute the same programs that serializers
walk. Serde names serve as stable token IDs, so `TriggeredAbility` still
serializes as `Ability::Triggered` on `0.4.x`. Programmatic registration
panics on [runtime-only effects](../docs/engine.md#cards-as-programs).

Use `pack.compiled(id, face)` for the exact registered printing, inset or
left half of a split card. A back face has its own row. Copy exceptions and
edits can keep the id while changing the face. When lookup returns `None`,
compute the requested facts from the actual face.

- `BoardFeature` uses the same bits for possible printed rules and
  functioning rules on the layered board. A positive match on the printing
  still needs a layer check.
- Open matches use `ContentPack::transitive_history(id)` to include tokens,
  emblems, meld results and back faces. Late registration clears the cache.
  Closed matches use `HistoryMask::closed` to keep rosters private.
  Payment receipt reads stay local to the source face.
- `ValueNeeds` checks evaluator bindings. `ContextMask` records which facts a
  program reads. Both `TimesKicked` and `TimesAdditionalCostPaid` read the
  source's cast payment, but only the latter can run during spell pricing.
  The compiler caches context reads for nonmodal spells and printed triggers
  including their intervening conditions. Analyze chosen modes, splices and
  grants from the instructions in play. Delayed programs retain only source
  reads from the enclosing resolution.
- `EvaluationTime` classifies reads by when their values become fixed.
  `Announcement` keeps costs, X and chosen segments. `TriggerOccurrence`
  keeps the event context. At `CastCompleted` (CR 601.2i), the engine evaluates
  `CompiledFace.cast_completed` once and saves one bit on the bound spell.
  Copies clear it (CR 707.10). `ResolutionStart` locks amounts such as
  `Modification::SpellCost` (CR 608.2h). `Continuous` reads such as damage
  floors use the live value at each event.
- **Interned symbols (`state/src/symbol.rs`)**: `SubtypeId(u32)` indexes the
  static CR `SUBTYPES` prefix (with a cold dynamic tail). Catalog decoding
  interns subtypes on printed faces, modifications and predicates. Copies
  keep the IDs on their own face. Layer 4 stores up to four subtypes inline.
  `NameId(u32)` preserves the joined name and indexes its individual parts.
  `ContentPack::default()` freezes the decoded names for lock-free reads.
  `NameId::EMPTY` never matches a name predicate (CR 201.2a). `Supertypes`
  keeps the ordered spellings for serialization and a one-byte mask for
  case-insensitive membership. `CounterKind` stays its 1-byte enum
  (`Symbol::Counter(CounterKind)`). Serialization always resolves symbols back
  to strings, and interned IDs never decide ordering.
- **Compiled predicates** in `state/src/predicate.rs` keep common tests in
  `FastLeafMask` and share less common leaves and child predicates through
  `Arc<PredicateExtra>`. Each `CardPredicate` fits in 64 bytes. Its
  `PredicateDomain` includes reads from every alternative and exclusion.
  `PredicateTarget` supplies live, last known, or printed facts on demand.
  The `WirePredicate` adapter in `state/src/predicate/wire.rs` preserves
  `0.4.x` JSON, catalog bytes and token field order, including
  `"dealt_damage_this_turn"` for Rust's `was_dealt_damage_this_turn`.
- **Object forms and intrinsic rules** live in `state/src/game_object.rs`
  and `state/src/ability.rs`. Ordinary front faces need no `Object.form`.
  A boxed `ObjectForm` holds printed or copied values, an optional face-down
  mask and an optional choice. Face pairs own their orientation.
  Pending and stacked rules triggers carry `TriggerCarrier::Intrinsic`
  (`SiegeDefeat`, `Decayed`, `SpeedIncrease`, `MonarchDraw`, `MonarchCombatDamage`).
  Descriptions and v61 serialization still use the corresponding condition.
- **Hidden information** is recorded in [`KnowledgeState`](src/flow/knowledge.rs)
  before moves or shuffles erase evidence. Borrow [`game.view(viewer)?`](src/flow/view.rs)
  once per position to share visibility checks across observations, policy input,
  descriptions and sampling. See [viewer roles](../docs/engine.md#observations).
- [**Execution**](src/flow/decision.rs) keeps the active frame inline and
  its callers in a vector. Child scopes inherit bindings and return selected
  results. [Lexical blocks](src/flow/decision/program.rs) share both with
  their enclosing scope.
- [**Event batches**](src/flow/proposed_event.rs) keep stable event IDs
  across replacements. A single proposal and its first replacement fit inline.
- [**PaymentProblem**](src/flow/mana/problem.rs) checks a candidate against
  the menu's shared supply and finds an ordered payment when needed.

In a game every object has a kind (`ObjectKind::Card`, `Token`, `Emblem` or
`Copy`): a token is never
a card, every zone change makes a new object with a new `ObjectId` while a
`CardId` follows the physical card, and
each zone holds only the objects the Comprehensive Rules allow it
([objects and zones](../docs/engine.md#objects-and-zones)). The engine runs these values
directly, and
the learning catalog (`src/cards/tokens.rs`, `managym.catalog_tokens`)
derives printed policy tokens from it. `managym.runtime_tokens` adds symbols
that appear during play. See [program-token vocabulary](../docs/engine.md#program-token-vocabulary).
`src/cards/pool.rs` marks non-fixture `DefinitionKind::Card` rows eligible for
deck entry, excluding `Conspiracy` cards (CR 315.1, 315.3). `src/world.rs` filters the pool by set. Known rules bugs are
tracked as Tasks without revoking playability. Keep
decklist data separate from card behavior; see
[the content contract](../content/semantic/README.md).

Dependencies flow inside `managym-engine` from agent to flow to state/infra.
Across crates, `managym` depends on both `managym-engine` (`src/`) and
`managym-cards` (`cards/`), and both depend on `managym-state` (`state/`).
Editing `src/python/bindings.rs` therefore recompiles `managym` without
rebuilding `managym-engine` or `managym-cards`.
The engine uses the catalog as a dev-dependency for its unit tests. Card tests
link `managym` and share `managym-test-support` with rules tests. The support
crate depends only on the engine, so card edits leave it fresh.

Authored setups come from `AuthoredSetup::player_config` (Python:
`managym.authored_deck_setup(setup, deck_key)`, naming the setup by preset or
by the `pack_key` frozen evidence records). The setup resolves each card key
against eligible rows in the world pool. Carry that complete config
when swapping seats or rebuilding roots: deck and sideboard together identify
an authored setup. `PlayerConfig::new` intentionally gives custom setups an
empty sideboard; it does not infer one from card names or a matching main deck.
Sideboard rosters are fixed at setup, and remaining copies are derived from
absence from game zones. They are not part of the library or a new game zone.

Viewer observations carry remaining owner copies in `agent_sideboard`, using
private `candidate_id` values that join Learn action focus. While a
[sealed booster pack](../docs/engine.md#sealed-booster-packs) choice is pending,
`agent_sideboard` also carries the publicly revealed opened-pack cards for both
viewers without changing actual sideboards or sideboard counts. These are
outside-game descriptors, not `CardData` with a fabricated zone or in-game
`ObjectId`. Decklists visible to the viewer expose initial and remaining
sideboard counts by definition. Copy candidates are private to the owner. Python
observation JSON and validation use the native Rust implementations so new
visibility fields cannot drift.

Both policy-input layouts
give each offered, selected or publicly revealed sideboard copy its own node. Other
copies stack by owner and printing when the viewer knows that owner's decklist
and its main deck or a visible in-game object can access outside the game.
A main-deck Pop Quiz therefore shows available Lessons before casting. A Pop
Quiz left in the sideboard cannot disclose that inventory.

Outside-game nodes have `zone = 0`. The expanded layout (`card_frames=True`)
also sets `outside = 1`
to distinguish them from departed targets. A Learn offer points to the Lesson
to retrieve or the hand card to discard. Under turn control the controller
can see their own disclosed inventory, while the controlled player's closed
sideboard stays hidden and Learn offers only hand choices and decline.
After retrieval, both viewers know a minimum count of the revealed Lesson in
hand without identifying a hand slot.

Shared effects (`agent/shared_effects.rs`) factor resolved `EffectRecords` and
functioning static player-protection grants (`PlayerHas` with
`GrantStatic(Protection(_))`) for viewer `Observation`, `DecisionView`, and
text observations: complete equal payloads share one header and typed detail
slice, with one explicit membership per entry. Controller, exact source
appearance, timestamps, fixed affected sets and duplicate edges survive.
Public object IDs are joins; private object storage slots do not enter this view.
Projection never mutates or semantically coalesces the engine’s records.

Catalog naming uses `Decision::NameCard` over a shared immutable `NameVocabulary`.
The catalog builds sorted names once, including printed card faces and meld
results. It also retains the fixture back faces Kelp Warden and Tidal Haven to
preserve recorded name-choice indices. Decisions and forks share that
allocation, and canonical state records its digest. A decision holds a
`NameScope` over all names or the printed artifact names for Dispossess. A
scope over `NAME_BRANCHING` (64) names offers a deterministic balanced
partition of its eligible names. Choosing a group only narrows the scope.
Dispossess and The Rise of Sozin then search the target player's zones when
the player commits a name. Public names and optional learning definition
references are separate from in-game objects and deck admission. The policy
input represents an offered catalog name with a text token. A group
offer carries a group marker and the names at both ends of its span.
The naming instruction retains the eligible-name filter.

See [policy inputs](../docs/observation-and-model.md#catalog-naming-input).

Spells and triggered abilities announce their modes in printed order before choosing targets.
Each offer names one remaining bullet. Once the minimum is met, the player can
finish choosing modes. Reaching the limit or exhausting the remaining bullets
starts targeting immediately. Spells and abilities choose targets in clause order.
A divided clause assigns its shares before targeting moves to the next clause.
Spell and activation payment follow targeting. Independent target
clauses use `Effect::TargetClause` directly in the spell or ability program,
or directly in a mode chosen before placement. Each clause declares its
`TargetSpec` once — on `Effect::TargetClause` or on the first inline
target-reading selector of an implicit single-target program — and later reads
in that placement scope are spec-less back-references. Effects within a clause
share its targets. A reflexive or delayed trigger starts its own program and
chooses its own targets when it goes on the stack.
Repeated specs in separate clauses may choose the same object. A resolving
frame retains its active clause and each chosen slot's resolution-start eligibility
across suspended decisions (CR 608.2b). All target selectors (`Target`,
`Targets`, `ClauseTarget`, `AllTargets`) read those retained legal slots without
falling back to the source, triggering context, or another clause; live
presence checks separately prevent following departed objects (CR 400.7).
Spells, activated abilities, and triggered abilities all hold a `Program`
(`Program::Effects` or `Program::Modes`), so a spell or ability's controller
chooses CR 700.2 modes from `Program::Modes` before choosing targets during
casting, activation, or trigger placement (CR 601.2b, 602.2b, 603.3c, 700.2b).
A [`BoundProgram`](state/src/bound_program.rs) stores the instructions chosen
for a spell or ability in announcement order. A single segment fits inline.
Repeated modes and forks share immutable text through `ProgramRef`.
[Spell binding](src/flow/spell_program.rs) adds splices only at simultaneous
reveal (CR 702.47b).

Target slots, relations, resolution frames and policy spans use
`ClauseId { segment, local }`. The announcement cursor counts clauses in offer
order, including declined ones. Saved answers and frames use `ClauseLayout`
to recover ordered indices for `Effect::SelectTargetRequirement`, observations
and version 61 replays. Only multi-segment layouts need a shared table of
cumulative clause counts.

A modal activated ability keeps one `AbilityKey` across all bullets, so
`once_each_turn`, `once_only`, and per-ability `unchosen` /
`unchosen_this_turn` history apply to the whole ability. The stack shows the
chosen modes and stack copies retain them (CR 700.2g). An intervening "if"
must hold when the ability fires and again when it starts resolving (CR 603.4).
Observations project the condition and program together as a `TriggerRuleBody`.
A suspended resolution shows its selected effects, and the trigger stays on the
stack until it finishes.

An inherited trigger keeps its source, donor definition and ability slot
through placement, copying and resolution. Per-turn counts for both triggered
and activated abilities share one ledger keyed by source incarnation, printed
face or acquired grant, and ability slot. See the
[resolution contracts](../docs/engine.md#resolution-contracts) for event
descriptions, once-each-turn uses and departed spell copies.

Mode and target choices, changes of target, and resolution all check
source-relative restrictions. A power bound reads the live source's
effective power or its last battlefield power after departure. On a
departure-following trigger (CR 400.7e, f), “another” also excludes a
departed source's immediate graveyard arrival—including both halves of a
melded source—until each changes zones again. Illegal slots remain
positional, and zero optional targets still resolve.
A predicate for a creature that entered this turn reads that exact
battlefield appearance. A creature that leaves and returns can qualify as
the new appearance. Gallia and Mabel can target a qualifying creature
controlled by either player.
`ObjectSelector::Targets` applies one verb to all eligible slots of that clause
in one event batch. `ForEachTarget` instead runs a separate child program per
slot, retaining its position across choices. Leaves from the Vine's simultaneous
counter placement uses the former.
A clause with `TargetRequirement.division` assigns its total among the chosen
targets before moving to the next clause or paying costs (auto-assigning when
only one legal split remains), and reads each legal slot's share through
`EffectValue::TargetDivision`. The stack retains the shares in target order.
Biogenic Upgrade uses that same clause division for its three +1/+1 counters:
it places the announced shares in one batch, then reads the new counts for
doubling.
Graveyard targets
carry an exact `ObjectId`, so continuations cannot follow a physical card into
the object it later becomes. Mutate permanents at their event authority;
source-relative effects require the original battlefield object.

For a damage trigger (including `DealsDamage { per: Batch }` totals), a
life-gain or life-loss trigger, or a counter-placement trigger,
`EffectValue::TriggeringAmount` reads the amount of the event that fired it:
the damage dealt, the life gained or lost, or the counters placed — leaving
`EffectValue::X` strictly for CR 107.3 X and explicit delayed-trigger `x`
captures. `ValueNeeds::ANNOUNCED_X` also binds `EffectValue::X` in
`intervening_if` on `YouCastThis` and self-ETB triggers (such as Ravenous),
reading the entering spell's announced X while keeping static abilities and
`While { holds }` unable to read `EffectValue::X` (CR 107.3m, 603.4). The player ordering
simultaneous triggers sees each amount in its offer, and both players see it
on the stack. Quilled Greatwurm counts all combat damage each creature dealt
in that step, including trample damage split across recipients. Drake Hatcher
puts that many incubation counters on its source even if its power has since
changed. Its activation
spends three incubation counters during payment. Countering the ability
leaves them spent, and resolving it creates the flying Drake.

A trigger that asks about a spell after it leaves the stack reads the spell
as cast. After Charring Bite is countered, the waiting trigger still sees a
red sorcery with mana value two. Its pending description names Charring Bite
even though Twinmaw Stormbrood is a creature card again.

An activation with a filtered discard cost is offered only when a card in
hand satisfies the filter. Solitary Cell offers only legendary cards for
payment. The chosen card moves through the ordinary discard event, so
Tinybones and a discarded Titanbones trigger from that payment.

Death triggers check whether each permanent was a creature as it left the
battlefield. High-Society Hunter draws for each other nontoken creature that
dies alongside it, including a land that was copying a creature. Sacrificing
a creature token to its attack trigger puts a counter on Hunter without a draw.
That sacrifice also satisfies Cackling Prowler's end-step condition. Both
viewers can see whether a creature died this turn, including a token or a
land copying a creature. Exile does not count. The fact resets each turn.

Delayed abilities compose event matching, frequency, expiry, captured subjects
and a `Program`. `CreateDelayedTrigger.event` is either `DelayedEvent::Dies`
(an exact-object death watcher on the captured appearance) or
`DelayedEvent::Whenever(TriggerCondition)` for events such as attacks and
control changes. `DelayedFrequency::Once` consumes its watcher on the first match,
even if the occurrence is countered or later does nothing. `EachMatch` keeps
waiting until `DelayedExpiry::ThisTurn` removes the watcher at cleanup, or
`Never` supplies no stated expiry. Exact-object death watchers retire when the
watched appearance leaves, regardless of frequency. Expiry removes waiting
watchers, never queued or stacked occurrences.
`CreateDelayedTrigger.remember` resolves an ordinary `ObjectSelector` when the
ability is created. Its exact appearances travel through placement, stack and
suspended resolution; `TriggerSubject::Remembered` matches only those exact
captured appearances and `ObjectSelector::Remembered` never follows a departed
object into a new appearance. Event context (such as the spell just cast) stays
separate. End-step timing can wait for either player's step or the controller's,
independently of what was captured. Viewer-safe relations and text expose
the remembered references, expiry and frequency. Relation row kind 9 carries
frequency (column 28: 1 once, 2 each match); column 48 keeps its expiry meaning.
Missing historical frequency is unknown.

Public hand knowledge gives minimum counts by `CardDefId` without identifying
physical cards. `View` projects the library positions known to each viewer
from `GameState.knowledge` into `PlayerData.known_library`
([library knowledge](../docs/engine.md#remembered-library-positions)).
A face-down permanent reveals its printing when it leaves the battlefield or
the game ends, and a face-down spell when it leaves the stack without
resolving. A bounce adds one known copy to its owner's hand. A sampled world
backs a card that was cast face down only with a morph card.
[Face-down reveals](../docs/engine.md#recent-events-and-hidden-zone-moves)

Private moves discard uncertain locations and both world samplers preserve the
remaining facts. Under CR 401.5, a top card that changes during a cast,
activation or special action stays concealed through costs and nested mana
abilities. The engine reveals it when the enclosing operation commits if a
rule grants that access. Search forks by full clone: clone the
`Game` before a normal Command `apply` and compare `search_state::witness` to
check that the source is unchanged. Exercise nested choices through Commands,
not by direct calls to resolution helpers.

## Build and test

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features
cargo test
```

For a card edit in `cards/data/<set>.json`, run these from `managym/`.

```bash
cargo check -p managym-cards
MANAGYM_CARDS_FORMAT=write cargo test -p managym-cards --test catalog
CARGO_BUILD_JOBS=2 cargo test -p managym-cards --test h_l lea::ancestral_recall_draws_three -- --exact
```

Pass all affected `--test <root>` flags to one invocation. Add directed
engine or rules tests when `state/` or `src/` changes. CI runs the full suite.
[Card test roots, filtering and rebuild behavior](cards/tests/cards/README.md)

**CI runs the Rust suite in debug.** The engine guards its invariants with
`debug_assert!`, which compiles out of release. A test can pass in
`--release` and still fail CI.

After registering cards, meld results, or printed tokens, run
`uv run python scripts/refresh_card_fixture.py` to update the line-per-printing
snapshot (`managym/tests/fixtures/scryfall_cards/<set>.jsonl`) used by the offline
catalog and Oracle text checks.
[Scryfall printing check](cards/tests/cards/README.md#scryfall-printing-check)

`Env.state_digest()`, `GameSnapshot.state_digest`, and
`VectorEnv.state_digests()` all emit canonical match state hashes
(`MATCH_STATE_HASH_VERSION = 61`), which serialize stable card keys and bind
only the definitions referenced by the state (including runtime-created
tokens). Adding unrelated cards leaves unaffected state digests, digest-bearing
recordings, new Academy played games, Academy fixtures, conformance receipts,
and tactics admissions (which bind referenced definitions through
`managym.definitions_digest`) unchanged. `GameSnapshot.from_replay_json` accepts
snapshots from other catalogs when the restored state digest matches. Digest-less
recordings and checkpoints still check the whole-world identity in
`world_identity()["card_digest"]`. When rules
behavior, the hash format, or a card referenced by a conformance matchup
changes, inspect any drifted cases first, then re-record the canonical
conformance receipts in place with `./scripts/record-conformance` (git history
retains prior receipts; never add suffixed copies or new `-vN` directories). See
the [conformance fixture index](../conformance/README.md).

For an edit limited to `src/python/bindings.rs`, type-check the top crate from
`managym/` before rebuilding the extension (set `PYO3_PYTHON=../.venv/bin/python`
if the default `python3` is newer than PyO3 supports):

```bash
cargo check -p managym --features python
```

After changing Rust, build the Python wheel from `managym/` with the root uv
project and install the matching extension atomically. For a 3.12 compatibility
check, build for that interpreter in a separate environment.
[Extension rebuild instructions](AGENTS.md#rust-commands-and-bindings)

The [pinned Comprehensive Rules audit](https://github.com/loopflowstudio/manabot/blob/cac6fa27d/docs/rules/audit-2026-10/README.md)
inventories every numbered entry, with explicit unknowns and scoped evidence.
Card-shell checks and replay agreement do not independently prove rules
correctness. Prefer directed tests with independently specified outcomes and
small bounded combinations before adding longer random-game cohorts.

Check the committed inventory offline from the repository root with
`uv run python scripts/audit_rules.py`. Supplying `--source <downloaded-txt>`
also checks the pinned byte digest and exact source inventory. Do not upgrade
child rules merely because their family has a test or a matching citation.
The Prism/Treasure audit probe now follows explicit nested payment decisions
and passes its final mana, sacrifice and empty-stack assertions. Its original
failure remains historical evidence; this bounded pass does not certify all
payment rules. See the audit's
[ownership review](https://github.com/loopflowstudio/manabot/blob/cac6fa27d/docs/rules/audit-2026-10/unification.md)
before using its historical Task attribution.

### Comprehensive Rules example ledger

The ledger tracks all 278 worked examples in the Comprehensive Rules effective
2026-11-06. Each JSON line records the rule, its one-based example number
`n`, a one-line paraphrase and a status. Rows follow rules order.
[Example ledger](tests/fixtures/cr_examples.jsonl) · [Wizards rules edition](https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt)

Run the ledger guard in debug from the repository root.

```bash
CARGO_BUILD_JOBS=2 cargo nextest run --manifest-path managym/Cargo.toml \
  --test rules_tests -E 'test(cr_examples)' --test-threads 2
```

```text
    PASS [   0.02s] managym::rules_tests rules::cr_examples_ledger::cr_examples_ledger_is_valid
     Summary [   0.03s] 1 test run: 1 passed, 0 skipped
```

```json
{"rule":"510.1c","n":1,"status":"tested","test":"rules::cr_510_combat_damage::cr_510_1c_elvish_regrower_damage_split","summary":"Elvish Regrower can allocate all four damage among its two blockers in any split."}
{"rule":"111.4","n":1,"status":"tested","test":"cards::khm::cr_111_4_dwarven_reinforcements_unnamed_token_name","summary":"Dwarven Reinforcements derives a token name from both creature subtypes."}
{"rule":"704.8","n":1,"status":"needs","needs":["undying"],"summary":"Young Wolf's death snapshot retains its positive counter before counter cancellation."}
{"rule":"608.2f","n":1,"status":"out-of-scope","reason":"multiplayer","summary":"Blatant Thievery transfers the targets of all opponents in the same action."}
```

- **`tested`** — names `test` as `rules::<mod>::<fn>` (`tests/rules/<mod>.rs`)
  or `cards::<set>::<fn>` (`cards/tests/cards/<set>.rs`). The guard checks that
  the module and `#[test]` are unconditional. For a known bug, the test carries
  `#[ignore = "<task ID>: …"]` (six-hex ID or `MTG-<n>`) with a reason.
  Several rows may name one test. Removing the ignore restores default coverage.
- **`needs`** — carries a nonempty `needs` list of lowercase kebab-case slugs
  naming the missing mechanics, subsystems, or card definitions. For example,
  `["undying"]` names one mechanic and `["modular", "sunburst"]` names two.
- **`out-of-scope`** — carries `reason` for examples outside modeled 2-player
  competitive rules. Both `cr_examples.jsonl` and `external_scenarios.jsonl`
  enforce one of four reasons: `multiplayer`, `table procedure`,
  `unmodeled casual variant` (for example, Commander or stickers), or
  `upstream engine internals`. Missing catalog cards or unimplemented
  two-player mechanics belong in `needs`, never `out-of-scope`.

The [ledger guard](tests/rules/cr_examples_ledger.rs) checks the edition count,
rule order, example numbers, paraphrases, status fields and referenced tests.
Run `uv run --no-project python scripts/external_census.py` to find stale
`needs` entries in both ledgers.

To run a single referenced test from the repository root, select
`--test rules_tests` for `rules::` entries. For `cards::` entries, select
`-p managym-cards --test <root>` using the [card test roots](cards/tests/cards/README.md#test-roots)
and filter by the set and function without the `cards::` prefix.
Pass `--run-ignored all` to run a known-bug test.

```bash
CARGO_BUILD_JOBS=2 cargo nextest run --manifest-path managym/Cargo.toml \
  --test rules_tests -E 'test(cr_510_1c_elvish_regrower_damage_split)' --test-threads 2
CARGO_BUILD_JOBS=2 cargo nextest run --manifest-path managym/Cargo.toml \
  -p managym-cards --test h_l -E 'test(khm::cr_111_4_dwarven_reinforcements_unnamed_token_name)' --test-threads 2
```

To list every missing mechanic in the ledger with the rows each unlocks:

```bash
jq -r 'select(.status=="needs") | .needs[] as $s | "\($s)\t\(.rule) #\(.n)"' \
  managym/tests/fixtures/cr_examples.jsonl | sort
```

```text
arbitrary-count-targeting	608.2f #2
...
undying	704.8 #1
```

When adding or updating CR example tests:

- Put generic and multi-card scenarios in `tests/rules/cr_<section>_*.rs` and
  single-card scenarios in `cards/tests/cards/<set>.rs`.
- If an example names a card the engine lacks, define the full card in its
  first-printing set file when it composes from existing rules types or a small
  shared primitive; keep the row `needs` if any ability on the card requires a
  whole unimplemented keyword mechanic rather than authoring a partial card.
- Never weaken an example to make it pass. Fix a small general engine bug in
  the same change; otherwise leave the faithful test `#[ignore = "<task ID>: …"]`
  with a filed bug Task and mark the row `tested`.
- When updating to a newer Comprehensive Rules edition, update `RULES_EDITION`
  and `EXAMPLE_COUNT` in `tests/rules/cr_examples_ledger.rs` and classify every
  added example as `tested`, `needs`, or `out-of-scope` in the same change.

### External-engine rules scenarios ledger

The ledger maps whole-file catalog coverage from XMage and Forge — every XMage
test file named for a catalog card, the pinned XMage mechanic suites, and
every Forge rules or simulation test file naming a catalog card — plus selected
rules scenarios from XMage, Forge and Phase to managym witnesses. The
Comprehensive Rules and Oracle rulings decide the expected outcome. For example,
CR 510.1c allows free combat damage assignment even when an older upstream test
expects blocker ordering.
[Scenario ledger](tests/fixtures/external_scenarios.jsonl) ·
[Comprehensive Rules effective 2026-11-06](https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt) ·
[XMage](https://github.com/magefree/mage/tree/2fa03deedc0950efa2a41563ea01c86823962524) ·
[Forge](https://github.com/Card-Forge/forge/tree/068513f95dba4820cd02d9c7c96581559f364fda) ·
[Phase](https://github.com/phase-rs/phase/tree/9afbeabdbb819761a01ea3b4b3267247befe4f8d)

Each JSON line identifies one upstream test by `(engine, source_file,
source_test)`. Use `xmage`, `forge` or `phase` for the engine. Copy the
repository-relative path and test name from the pinned revision. Record the CR
subrule the scenario turns on in `rule` (also for single-card rows; find a
card's rows by `source_file`) and describe the behavior in a one-line
`summary`. Sort rows by numeric rule, then by engine, path and test name.

```json
{"engine":"forge","source_file":"forge-gui-desktop/src/test/java/forge/game/combat/PlayerMustAttackTest.java","source_test":"neverRequiredToPayForAnAttack","rule":"508.1d","status":"needs","needs":["player-must-attack"],"summary":"A player may declare no attackers when their only attack would require paying a cost."}
{"engine":"xmage","source_file":"Mage.Tests/src/test/java/org/mage/test/combat/FirstStrikeTest.java","source_test":"firstStrikeLostMidCombat","rule":"702.7c","status":"tested","test":"rules::cr_702_keywords::cr_702_7c_losing_first_strike_after_first_damage_step_skips_regular_damage","summary":"A creature that loses first strike after dealing first-strike damage deals no regular combat damage."}
{"engine":"xmage","source_file":"Mage.Tests/src/test/java/org/mage/test/cards/cost/kicker/GatekeeperOfMalakirTest.java","source_test":"testCard","rule":"702.33e","status":"tested","test":"cards::zen::gatekeeper_of_malakir_triggers_only_when_kicked","summary":"Paying the kicker cost enables the creature's enters trigger, which makes the targeted player sacrifice a creature."}
{"engine":"xmage","source_file":"Mage.Tests/src/test/java/org/mage/test/multiplayer/BloodchiefAscensionTest.java","source_test":"test_BloodchiefAscension_DieBeforeEndTurn","rule":"800.4j","status":"out-of-scope","reason":"multiplayer","summary":"A turn continues to completion without an active player after that player leaves a multiplayer game."}
```

- **`tested`** — names an unconditional `#[test]` in a registered module.
  Reuse a `rules::<module>::<test>` or `cards::<set>::<test>` witness whenever
  it covers the scenario; several rows can share one test. Put general and
  multi-card witnesses in `tests/rules/cr_<section>_*.rs` and single-card
  witnesses in `cards/tests/cards/<set>.rs`. Use catalog cards or
  scenario-local effects; substituting an unauthored vanilla or generic-removal
  dummy is fine when its text is irrelevant, but never weaken an interaction
  with an unauthored mechanic. Fix localized bugs in `src/flow/` or a single
  card definition in `cards/data/<set>.json`. For a larger divergence, file one
  Task per root cause, keep the failing assertion, and mark the witness
  `#[ignore = "<task ID>: <reason>"]`.
- **`needs`** — lists one or more missing mechanics, subsystems or substantive
  unauthored card definitions as lowercase kebab-case slugs (use the mechanic's
  slug when a mechanic is missing, or the card's name when only the definition
  is). Reuse slugs across both ledgers so one search finds all affected rules.
- **`out-of-scope`** — use one of the [four CR ledger reasons](#comprehensive-rules-example-ledger).
  For example, XMage turn rollback and Forge cache checks cover
  `upstream engine internals`.

After adding a card batch, run the census from the repository root:

```bash
uv run --no-project python scripts/external_census.py
```

A clean run exits 0 and ends with:

```text
missing ledger rows: 0
stale ledger rows: 0
```

Missing or stale rows cause exit 1. Missing or malformed ledger files also
fail the run.

- Classify each missing `@Test` in whole-file scope in `external_scenarios.jsonl`.
- Check `no such test at the pin` against the pinned source file and method.
- In either ledger, a stale `needs` slug matches a catalog face
  (`now a catalog card`) or a normalized definition identifier in
  `cards/data/*.json` (`now used by <file>.json`). Link or write a witness,
  remove the satisfied slug if other blockers remain, or narrow an ambiguous
  slug to the missing capability, such as `bestow-aura-fallback`.

The census uses only the Python standard library and runs locally. The first
run fetches pinned sparse checkouts under `.cache/external/`. Later runs reuse
the cache and expand older Forge checkouts to include `forge-game` for
curated references. Whole-file discovery still uses the existing suite
directories. Selected topic-file and Phase rows stay curated by hand.

The offline Rust guards check row order, source uniqueness, status fields
(including the four allowed `out-of-scope` reasons) and registered test
references. The external guard also requires a tested row for each engine.
[External ledger guard](tests/rules/external_scenarios_ledger.rs)

```bash
# Check both ledgers offline.
CARGO_BUILD_JOBS=2 cargo nextest run --manifest-path managym/Cargo.toml \
  --test rules_tests -E 'test(cr_examples_ledger_is_valid) | test(external_scenarios_ledger_is_valid)' --test-threads 2

# Run all active rules witnesses, or count ledger rows by rule section, engine and status.
CARGO_BUILD_JOBS=2 cargo nextest run --manifest-path managym/Cargo.toml \
  --test rules_tests --test-threads 2
jq -r '[(.rule|split(".")[0]), .engine, .status] | @tsv' \
  managym/tests/fixtures/external_scenarios.jsonl | sort | uniq -c

# Find all rows for one card test file, or affected rules across both ledgers.
jq -r 'select(.source_file|endswith("/DoublingSeasonTest.java"))|[.source_test,.status,(.test//.reason//(.needs|join(",")))]|@tsv' \
  managym/tests/fixtures/external_scenarios.jsonl
jq -r 'select(.needs|index("multi-blocking")?)|.rule' \
  managym/tests/fixtures/{cr_examples,external_scenarios}.jsonl

# Locate filed bugs across both rules and card tests, then run ignored tests.
git grep -n 'ignore = "' -- managym/tests/rules managym/cards/tests/cards
CARGO_BUILD_JOBS=2 cargo nextest run --manifest-path managym/Cargo.toml \
  --test rules_tests --run-ignored only --test-threads 2
CARGO_BUILD_JOBS=2 cargo nextest run --manifest-path managym/Cargo.toml \
  -p managym-cards --test hob --run-ignored only --test-threads 2
```

### Oracle rulings ledger

The ledger records Wizards rulings attached to deck-entry cards in
`managym_cards::catalog()`. Every catalog card is audited in either the ruling
ledger or the zero-ruling list; VOW, FRA, HOB, FIN, TLA, TLE, FDN, and MSH also pin
their deduplicated ruling counts in `CLOSED_SETS`, including reprints.
Meld rulings appear on the component cards. General release-note rulings have
their own ledger below.
[Oracle rulings and cards audited with zero rulings](tests/fixtures/oracle_rulings/) ·
[Scryfall bulk data](https://scryfall.com/docs/api/bulk-data)

When adding cards, rebuild the extension and refresh the printing records.
The census joins each card's Oracle ID to Wizards' ruling text and prints
JSONL stubs for missing rulings on stdout. The report and missing zero-ruling
keys go to stderr. [Card-batch handoff checks](../docs/development.md#card-batch-handoff-checks)

```bash
uv run python scripts/cards/refresh_printings.py <default-cards.jsonl.gz>
uv run --no-project python scripts/rulings_census.py --set <set> --dump-missing
uv run --no-project python scripts/rulings_census.py --transfer --set <set>
```

Review each stub against the ruling and the Comprehensive Rules. Replace the
authoring-only `comment` with a one-line `summary` and verify any prefilled
classification. Use one of the following dispositions.

| Status | Required evidence |
| --- | --- |
| `tested` | A registered Rust `#[test]` named by `test` as `cards::<set>::<fn>` or `rules::<module>::<fn>`. Fix a divergence or file it and mark the reproducer `#[ignore = "<bug task ID>: <reason>"]`. IDs may be six lowercase hex digits or `MTG-<n>`. |
| `needs` | One or more missing card or mechanic slugs in `needs`. Reuse the lowercase kebab-case slugs from the other rules ledgers. |
| `out-of-scope` | A specific `reason`, such as Commander, multiplayer, table procedure, or an informational note. Check the catalog for another card exercising the same condition before marking a ruling `out-of-scope`. |

Each row has a unique `(card, ruling_hash)`. Append each batch's new rows to
the shard. The hash is the first 12 lowercase
hex digits of SHA-256 over the text after straightening curly quotation marks,
collapsing whitespace to single spaces, and trimming. Keep the earliest
publication date in `YYYY-MM-DD` form. Identical text across cards shares
its summary. Each card's row records the witness, missing dependencies, or
scope that applies to its setup. When these differ, the census prefills only
the summary. Reuse a witness only when it verifies the ruling's actual
behavior; when an Oracle ruling restates a release-note ruling, give both
ledgers the same disposition. Write Oracle rulings to `oracle_rulings/<set>.jsonl`,
using the set in the card's definition key. For a card with zero rulings, add
its key at the end of that set's `<set>.none.txt` in the same directory. Local `lf sync`
union-merges additions to the same set file.

To read all rulings for a card, select its definition key.

```bash
jq 'select(.card == "vow.arm_the_cathars")' managym/tests/fixtures/oracle_rulings/vow.jsonl
```

Run both checks from the repository root.

```bash
(cd managym && CARGO_BUILD_JOBS=2 cargo nextest run --profile ci \
  --ignore-default-filter --test rules_tests -E 'test(oracle_rulings)' --test-threads 2)
uv run --no-project python scripts/rulings_census.py
```

A clean whole-catalog census prints:

```text
rulings snapshot: 2026-12-06T22:00:33.124+00:00
scope: catalog (2147 cards: 1246 with 5288 rulings, 901 with none)
ledger rows: 5039 tested, 3 ignored, 99 needs, 147 out-of-scope
missing rulings: 0
missing zero-ruling cards: 0
stale rows: 0
```

The offline guard checks row schema, unique identities (accepting any line order
after a `merge=union` merge while rejecting duplicate keys), shared
summaries, and test references. It requires every
catalog card to appear in exactly one ruling fixture and verifies the pinned
counts for closed sets. The printing-record guard checks that every card
has a record and a unique Oracle ID.
[Ledger guard](tests/rules/oracle_rulings_ledger.rs) ·
[Printing records](cards/src/printings/)

The census fetches a fresh Scryfall snapshot. Use `--rulings <path>` for local
JSONL or gzip and repeat `--set` to scope an audit to specific sets. A changed
publication date or a `needs` card now in the catalog counts as stale. In-flight
and partial sets stay unpinned until they close.

#### Cross-card ruling transfer

Cards with no Wizards rulings (listed in `*.none.txt`) or only one ruling often
share an engine primitive with ruling-rich cousins whose rulings surface edge
cases such as unpreventable damage (CR 615.12). Pass `--transfer` to run an
offline report over `cards/data/*.json` and `oracle_rulings/*.{jsonl,none.txt}`
without contacting Scryfall:

```bash
uv run --no-project python scripts/rulings_census.py --transfer --primitive DamageTransform
```

```text
DamageTransform::PreventAndAddCounters (2 cards: 1 sparse, 1 cousin)
  targets:
    spm.anti_venom_horrifying_healer (none)
  cousins:
    m21.nine_lives (5 rulings)
      - Nine Lives gets an incarnation counter even when it can't prevent the damage.
      ...
...
DamageTransform::PreventWithSideEffect (5 cards: 3 sparse, 2 cousins)
  targets:
    dsk.the_mindskinner (1 ruling)
    spm.anti_venom_horrifying_healer (none)
    vow.magma_pummeler (1 ruling)
  cousins:
    m21.nine_lives (5 rulings)
      - Nine Lives gets an incarnation counter even when it can't prevent the damage.
      ...
    thb.polukranos_unchained (10 rulings)
      - Damage that can't be prevented is dealt to Polukranos while the same number of +1/+1 counters are removed, before lethal damage is checked.
      ...
```

The report extracts `DamageTransform::*`,
`DamageTransform::PreventWithSideEffect` (`PreventAndAddCounters`,
`PreventAndRemoveCounters`, `PreventAndMill`), `ReplacementEffect::*`, and
`StaticAbility::*` from card definitions. The
`StaticAbility::Continuous/<Modification>` families include matching
`ApplyContinuous` effects from spells and abilities. The report lists damage
transforms first, then replacements, then static abilities, with the smallest
families first in each group.

Families larger than 25 cards are omitted by default so broad primitives such
as `ModifyPt` stay out of the report. Override the cap with `--max-family N`.
Repeat `--set <set>` to narrow targets to a card batch (including reprints)
while keeping cousins and family sizes from the full catalog. Filter names
with `--primitive PREFIX`. With `--json`, each line gives the `primitive`,
`family_size`, `targets` mapping card keys to ruling counts, and `cousins`
mapping card keys to lists of ruling summaries. Check each summary for
relevance to the shared ability.

```bash
uv run --no-project python scripts/rulings_census.py --transfer --set <set>
```

### Release-note mechanic rulings ledger

Each covered set has one row per mechanic ruling or prose rules update in
Wizards' release notes, including rulings for returning mechanics. When adding
a set, record its code, release-note URL and ruling count in the guard's
`SETS` table. Append new rows, numbering rulings
from 1 within each section in `mechanic_rulings/<set>.jsonl`. Local `lf sync`
union-merges additions. The offline guard accepts any line order and rejects
duplicate `(set, mechanic, n)` keys. Give each ruling its governing CR subrule
and a one-line paraphrase.
[Mechanic rulings ledgers](tests/fixtures/mechanic_rulings/) ·
[Guard and release-note sources](tests/rules/mechanic_rulings_ledger.rs)

Use the [CR example ledger's status fields](#comprehensive-rules-example-ledger).
A `tested` row points to a test using a real card from the set, or to a
rules test for an engine-wide change. Follow current Comprehensive Rules
when they supersede a published ruling. Keep the original ordinal and explain
the change in the summary. For `needs`, name the missing behavior or card.
Commander rulings and informational notes can be `out-of-scope`.

Name the ruling beside its test, for example
`// Release notes: vow/cleave #1 (CR 702.148a)`. When several sets share a
ruling, put the scenario in `tests/support/cards.rs` and call it with each
set's card. Card-specific Oracle rulings can reference the same test.

Run the guard from the repository root to print the count table for a closing
PR. The `tested` column counts rows with active witnesses. The `ignored`
column counts rows whose witness carries a bug ticket. The guard reads test
attributes to produce these counts.
[Card-batch handoff checks](../docs/development.md#card-batch-handoff-checks)

```bash
CARGO_BUILD_JOBS=2 cargo nextest run --manifest-path managym/Cargo.toml \
  --test rules_tests -E 'test(mechanic_rulings)' --no-capture
```

Inspect one section.

```bash
jq 'select(.set=="vow" and .mechanic=="cleave")' managym/tests/fixtures/mechanic_rulings/vow.jsonl
```

### Judge rules Q&A ledger

The ledger covers English Cranial Insertion columns from January 2021 through
the July 2025 hiatus. Verify each interaction against current Oracle text and
the Comprehensive Rules effective November 6, 2026.
[Judge Q&A ledger](tests/fixtures/judge_qa.jsonl) ·
[Archive index](tests/fixtures/judge_qa_index.json) ·
[Comprehensive Rules](https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt) ·
[Cranial Insertion](https://www.cranial-insertion.com/)

The census resolves card links in the prompt and quiz choices against the live
catalog across front faces, back faces, Adventure/Omen/Prepared insets, split
halves, and `Front // Secondary` autocard links (ignoring basic lands):

- **`required`** is the mandatory closed gate enforced by `check`:
  `FOUNDATIONS_COLUMNS` (4314 and 4318) in full; `QUIZ_COLUMNS` whose linked
  nonbasic cards are all catalogued (including cardless questions); and any
  question whose linked nonbasic cards are all catalogued with at least one
  from a closed set in `SETS` (`fdn`, `tla`, `fra`, `hob`).
- **`candidate`** is the full-catalog scope: every `required` question plus any
  anchored question with at least one linked nonbasic card where all linked
  nonbasic cards exist in the live catalog.

Record any unbuilt card or mechanic an interaction requires, including cards
named without links.

Each row has a unique question permalink (`url`), publication `date`,
one-line `summary`, and current CR subrule (`rule`). Sort by numeric rule,
then URL. An out-of-scope question governed solely by tournament policy can
omit the rule and sorts first. Coverage uses the same statuses as the
[CR example ledger](#comprehensive-rules-example-ledger).

- `tested` names a Rust witness as `rules::<module>::<test>` or
  `cards::<set>::<test>`. Fix divergences or tag a reproducing witness with
  `#[ignore = "<bug task ID>: <reason>"]`.
- `needs` lists missing mechanics or cards as lowercase kebab-case slugs.
  The report counts these questions as blocked.
- `out-of-scope` gives the `reason`, such as multiplayer or tournament policy.

Record CR numbers printed in the answer under `cites`. Use `disagreement`
for an answer that was wrong when published, or `superseded` to name a later
rules or Oracle change. Both apply alongside the coverage status. For example,
the Bear Cub witness tests damage assignment under CR 510.1c, and its
`superseded` note records when Foundations removed blocker ordering.
[Bear Cub question](https://www.cranial-insertion.com/article/4302#q5)

For `judge_qa.jsonl` edits, `scripts/verify_plan.py` runs the Rust guard and
offline census without building the native extension. Local card-source checks
are Rust-only. Before publishing a card batch, run `check` (the default when no
subcommand is given) to verify every ledger row against `candidate` and confirm
zero missing `required` rows or stale entries. Curated rows for any `candidate`
question across the live catalog are admitted and validated alongside the
closed gate; `check` also reports the remaining unmined candidate backlog.
CI's Python Unit Tests run `check` on catalog, ledger, index, and census script
changes. Update newly required questions and catalogued `needs` slugs in the
same PR, with witnesses for `tested` rows.

```bash
CARGO_BUILD_JOBS=2 cargo nextest run --manifest-path managym/Cargo.toml \
  --test rules_tests -E 'test(judge_qa_ledger)' --test-threads 2
uv run --no-project python scripts/judge_qa_census.py check
```

A clean census prints output like:

```text
index: 236 columns (4307 questions) since 2021-01-01
required: 70 (tested 66, blocked 1, out-of-scope 3)
candidates: 974, rows 86 (888 unmined)
overlays: superseded 1, disagreement 0, ignored divergences 0
superseded: tested 1, blocked 0, out-of-scope 0
missing ledger rows: 0
stale ledger rows: 0
```

Use `mine` to print full-catalog `candidate` questions as JSON lines. Pass
`--unmined` to omit questions already recorded in `judge_qa.jsonl`, repeat
`--set CODE` to filter by a linked card's first-printing set code, or repeat
`--card NAME` to match any linked card by normalized name (including insets and
split halves):

```bash
uv run --no-project python scripts/judge_qa_census.py mine --unmined --card "The One Ring"
```

```json
{"url": "https://www.cranial-insertion.com/article/4079#q18", "date": "2023-08-28", "title": "Back to School, 6th Edition", "cards": ["The One Ring", "Ragavan, Nimble Pilferer"], "cites": []}
{"url": "https://www.cranial-insertion.com/article/4042#q20", "date": "2023-07-03", "title": "Return of the Rules", "cards": ["The One Ring"], "cites": []}
```

If `judge_qa_index.json` is missing or disagrees with the pinned archive counts
or Comprehensive Rules effective date, `mine` and `check` exit 1 and prompt you
to run `fetch`. `fetch` is the only networked command (`--delay 1.5`,
`--cache-dir`, `--timeout 60`, `--retries 3`): it downloads the pinned archive
and Comprehensive Rules into `${XDG_CACHE_HOME:-~/.cache}/managym/judge_qa`,
validates each source by parsing before writing it to the cache, retries
transient HTTP, timeout, and truncated-body errors with backoff, and rewrites
`judge_qa_index.json` once every pinned source parses. Rerunning `fetch` after
a failure resumes from valid cached files. Run it after changing `ISSUES` or
the CR pin. `mine` and `check` apply `SINCE` when reading the index.

```bash
uv run --no-project python scripts/judge_qa_census.py fetch
```

To audit the index against upstream, pass a fresh directory to `--cache-dir`
and review `git diff -- managym/tests/fixtures/judge_qa_index.json`.

### Comprehensive Rules citation check

An offline guard verifies that every `CR <num>` citation under `managym/`
(`.rs`, `.py`, `.md` and card `notes` in `cards/data/*.json`, excluding
`target/`), repository `docs/` and the release-note ledger's `rule` field names a rule
in the pinned Comprehensive Rules (`cr_rules` in
[judge_qa_index.json](tests/fixtures/judge_qa_index.json), effective
2026-11-06). It proves the number exists, not that it is the right rule. Run it from the repository root:

```bash
CARGO_BUILD_JOBS=2 cargo nextest run --manifest-path managym/Cargo.toml \
  --test rules_tests -E 'test(cr_citations)' --test-threads 2
```

The scanner parses single citations (`CR 605.1a`), comma- and slash-separated
lists (`CR 601.2b, 605.3b`), range endpoints (`CR 601.2a–i`, `CR 704.5g-h`),
and bare section numbers (`CR 605`, accepted when any rule in that section
exists). A failure prints each `path:line` and unknown rule number so shifted
subrules (such as Meld moving to `713` or Adventures to `716`) are caught before
merge. When updating to a newer Comprehensive Rules edition,
`uv run --no-project python scripts/judge_qa_census.py fetch` refreshes
`cr_rules` in `judge_qa_index.json`.
[Citation guard](tests/rules/cr_citations.rs)

### Ability coverage fuzzing

`semantic_conformance coverage` sweeps catalog cards in bounded seeded play,
reports which printed abilities resolved, and records failure receipts for
panics, timeouts, invariant breaks, invalid ability attribution and
`AgentError`s. With native trivial-decision skipping enabled, the runner checks
engine invariants and new ability counts after setup and each command.
Run it in debug (without `--release`) so engine `debug_assert!` invariants stay live.

```bash
cargo run --locked --manifest-path managym/Cargo.toml --bin semantic_conformance -- \
  coverage --sets all --seed 24301 --max-commands 128 --case-timeout-ms 30000 \
  --report target/semantic-conformance/ability-coverage.json \
  --summary-md target/semantic-conformance/summary.md \
  --failure-dir target/semantic-conformance/coverage-failures
```

A passing sweep prints the report paths and counts.

```text
coverage: <definitions> definitions, <abilities> abilities (resolved <N>/<M> rated, <S> stacked_never_resolved, <U> never_reached; <A> applied, <P> never_applied), 0 failures
report: target/semantic-conformance/ability-coverage.json
summary: target/semantic-conformance/summary.md
played <cases> cases / <commands> commands
```

The optional `--summary-md` writes the Markdown that nightly CI publishes,
including coverage totals by ability kind and status and a replay command for
each recorded failure.

Scope selection takes either `--sets all|<csv>` (for example `--sets fdn` or
`--sets vow,fra,hob,tla,fdn`) or `--cards <csv>` using comma-separated catalog
keys (for example `--cards m13.krenko_mob_boss,lea.lightning_bolt`), never
both. A named set selects every catalog card printed in that set, including
reprints (matching `world::set_cards` and format admission — for example,
`--sets fdn` includes `m13.krenko_mob_boss`), while `--sets all` sweeps every
non-fixture card once. Unknown set codes or card keys fail before any game
starts.

In each card's first game, the selected front-face card starts in its owner's
hand. Both players keep their opening hands, and every card moved during setup
comes from its owner's 60-card deck. The owner has four of each basic land, two
ready Changelings, support spells in hand and cards in the graveyard. The
opponent has creatures of all five colors, an artifact, an enchantment, a
nonbasic land and targeted instants.

The selector prioritizes legal actions that exercise unresolved printed
abilities on the card's front, back and meld faces. For example, it taps a
wanted mana source to pay for a spell and passes priority to let a wanted
activation resolve. The catalog key and `--seed` determine tie-breaking.

The first game runs for up to `--max-commands` steps. With a cap of at
least two, unresolved abilities get a shared follow-up for each starting
zone they need. Their printed rules determine which cards, tokens and counters
to stage and which legal actions to prefer.

- **Battlefield.** The card starts ready. A planeswalker gets loyalty for
  its wanted activations. A Saga starts one lore counter below the earliest
  wanted chapter, including the chapter that transforms it for a back-face
  ability. The player who needs to scry gets a scry spell. A Werewolf can
  transform at upkeep after a spell-free turn or two spells cast by one player.
- **Graveyard.** The card can activate or trigger here, or use a cast route
  such as Disturb or Flashback. A follow-up can stage a land for graveyard
  landfall or Blood tokens for a sacrifice cost.
- **Hand.** Casting the card can exercise entry choices, Ward or a
  counterspell. The selector can satisfy raid before casting or wait for
  night so a Daybound card enters on its back face.
- **Omen and Adventure.** A separate hand game reserves the card for its
  inset spell. Prepared spells follow their printed route instead. The card
  starts in hand if it enters prepared, or on the battlefield if an ability
  there prepares it.

A follow-up for a mana ability allows either player to float mana at
priority. This also lets an opponent use a mana ability granted by the
tested card.

Shared games use half the command cap, rounded down. A battlefield game
can use the full cap for three or more loyalty activations or to transform
a Saga and use its back face. After the shared games, each remaining ability
gets a solo attempt at the full cap unless an earlier attempt resolves it.
The ability determines its staging. Its seed combines the run seed, card key
and ability key. Every follow-up ends early when its wanted abilities resolve.

Counts accumulate across a card's games, and each card and its back face are
measured only in that card's games, so their rows agree across `--sets all`,
`--sets <csv>` and `--cards <csv>` at the same seed and command cap. Meld
results can gain coverage in any game. In the summary and report, `cases`
counts completed front-face cards and `commands` totals steps across first
games, follow-ups and solo attempts.

The JSON report at `--report` is deterministic apart from `elapsed_ms`. It
lists every non-fixture `Card`, `BackFace` and `MeldResult` row in scope, with
each printed ability keyed by `(definition, face, kind, printed_index)`.
The definition uses the catalog key when assigned and the registered name
for a keyless meld result in the full sweep. Each ability has a status:

- **`resolved`** — `resolved > 0` (declining a "may" still resolves under CR
  608.2d; mana abilities increment `stacked` and `resolved` together; spells and
  abilities whose resolving effect ends the game, such as Felidar Sovereign,
  also count as resolved).
- **`stacked_never_resolved`** — `stacked > 0` and `resolved == 0` (countered,
  fizzled, failed intervening "if" triggers, or still on the stack when the
  command cap hits).
- **`never_reached`** — `stacked == 0` and `resolved == 0` (start-state,
  generator or rules-impossible slots).
- **`applied` / `never_applied`** — replacement and prevention effects, which
  never use the stack.

Keywords and ordinary statics are listed. Generated triggers for ward,
vanishing and fading count toward the printed keyword’s static slot. A static replacement can be
`applied` or `never_applied`. A static that grants a tracked ability receives
that ability's counts. Unused grants read `never_reached` for resolution or
`never_applied` for prevention and replacement. The report includes `totals`
by kind and status. `never_reached_by_kind` and `stacked_never_resolved_by_kind`
rank ability kinds by how many rows have that status, with sample cards; row
counts live in `totals`. The CLI prints `resolved N/M rated` for the resolution-rated rows.

The sweep counts both faces of the card under test and any non-fixture
meld result. A count for a missing or listed-only slot fails the case at
that step. The error names `(definition, face, kind, printed_index)`.
The sweep keeps rated counts from the failed attempt, skips the card's
remaining attempts and continues with the next card. The report writer
checks every retained count against the rated printed rows again.

Every distinct failure writes one `FailureReceipt` JSON under `--failure-dir`
(deduplicated by error string, keeping the shortest action tape). Coverage
receipt filenames include the card key. Each schema-v3 receipt records the
start, seeds, action tape up to the failing step, last checkpoint and error
string. The start contains the decks and `GameStateEdit`s. Two optional fields
record counters placed after the edits (`post_counters`, default empty) and
whether both seats can float mana at priority (`mana_floats`, default
`false`). The writer omits both fields at their defaults. Paired `fuzz`
receipts require those defaults and empty edits for an ordinary turn-one start.

The watchdog bounds each step and the initial setup by `--case-timeout-ms`
(default `30000`). On Unix it measures process CPU time. Other platforms use
wall time. A timed-out step writes a receipt with the pending action on the
tape and exits non-zero. Coverage writes partial reports for the completed cases
and prints its `coverage:` summary line. The Markdown names the stopped card.
In the JSON, `stopped_at` names that card and `not_run` lists the remaining
front-face keys. Pass those keys back as
`--cards "$(jq -r '.not_run | join(",")' report.json)"` when the list is nonempty.
A completed sweep also exits non-zero if any failure was recorded. The
`fuzz` watchdog uses the same 30-second default.

Replay any failure receipt from `coverage` or `fuzz` with:

```bash
cargo run --locked --manifest-path managym/Cargo.toml --bin semantic_conformance -- \
  replay target/semantic-conformance/coverage-failures/<receipt>.json
```

Replay follows the recorded `action_tape` for every `FailureReceipt` (so
coverage receipts keep reproducing even when selector heuristics change under
the same `content_digest`). If the engine no longer offers a recorded action,
replay reports a drifted reproduction. If the tape ends before the command cap,
replay also checks whether the next decision is stuck with a missing or empty
action space. It does not take another action. Timeout receipts report
`reproduced` with the timed-out step and its measured time, or
`no longer times out` with the slowest recorded step. Other failure receipts
compare the original step, action tape, last matching checkpoint and error.

For invalid attribution, replay reports the offending key and step while
the bug persists and exits non-zero with `no longer reproduces` after a fix.
Receipts omit the card under test, so replay checks all non-fixture cards,
back faces and meld results. If an unrelated support card fails that check
first, replay reports `failure reproduction drifted` with both errors.

### Differential conformance checks

The conformance runner checks the same properties in `fuzz`, `coverage`, and
failure-receipt `replay`. Each receipt records the action tape and the failed
property. These checks run outside the engine's normal game loop.

- **History.** At setup and after each command, fold the committed event
  ledger and compare it with current and previous turn history, casts, damage,
  attacks, graveyard arrivals, step draws, and day/night. Life totals start
  from the post-setup values so scenario life edits work. The fold also checks
  ordinals recorded in events, including draw number and mana spent casting.
- **No-op writes.** At setup, every 16 commands, and at the final boundary,
  apply no-op writes to a clone. Tapping a tapped permanent, removing an
  absent counter, and other no-ops must preserve the entire checkpoint,
  including the state hash and committed, pending, and observation event counts.
- **Replacements.** At those same boundaries, audit automatic replacements
  and player choices on clones. Candidate identities must be distinct, each
  effect may apply only once (CR 614.5), and a prohibition must leave the
  checkpoint intact with no replacement applied (CR 614.17). Constructed
  boards check precedence (CR 616.1c–g), affected players, and APNAP order.

The ledger omits some event-time characteristics. Combat-hit snapshots need
matching source appearances and recipients in ledger order. Land-entry and
+1/+1 counter history use bounds from recorded entries and placements. Meld
departures account for the second card's graveyard arrival. The exhaustive
`PlayerTurnHistory` comparison in `src/conformance/differential.rs` identifies
the fields that have no ledger event.

Run the checks in debug mode.

```bash
CARGO_BUILD_JOBS=2 cargo run --locked --manifest-path managym/Cargo.toml --bin semantic_conformance -- \
  fuzz --root conformance/semantic-kernel-w17-v6 --seed 24301 --cases 32 \
  --max-commands 512 --failure-dir target/semantic-conformance/failures

CARGO_BUILD_JOBS=2 cargo nextest run --manifest-path managym/Cargo.toml \
  --profile ci --test-threads 2 --ignore-default-filter \
  -E 'test(differential) | binary(semantic_conformance_tests)'
```

### Native allocator

Native builds use `mimalloc` by default (`default = ["mimalloc"]`). Pass
`--no-default-features` to Cargo to select the system allocator. Build and
install the matching extension from `managym/`, then measure native four-thread
collection from the repository root.
[Extension rebuild instructions](AGENTS.md#rust-commands-and-bindings)

```bash
uv run --no-sync python scripts/bench_sharded_collection.py --expect-allocator mimalloc
```

For the system comparison, pass `--no-default-features --features python` to
Maturin and `--expect-allocator system` to the benchmark. `--no-sync` preserves
the local build. The benchmark checks `managym.NATIVE_ALLOCATOR` before timing.
The separate Cargo feature `benchmark` counts Rust allocation requests
on either allocator and sets `managym.ALLOCATION_COUNTING` to true. Use it for
footprint diagnostics. Collection timings require counting to be disabled.

## Style

```rust
// filename.rs
// One-line purpose of file

use crate::flow::game::Game;
use crate::state::player::PlayerId;
```

Prefer explicit types and focused modules. Keep game behavior in enums +
`match` expressions instead of inheritance-like abstractions.

The default policy read accepts up to 512 offers. A wider decision raises
`managym.ObservationCapacity` at read time. An explicit
`action_overflow="first-legal"` retains the first `max_actions` legal actions
with their original indices and Commands. Native play and Academy retain
the complete set of legal actions. See [observation limits and compatibility](../docs/observation-and-model.md#observation-limits-and-compatibility).

The native policy-history suffix updates at event append. Viewer observations
share it. Preserve it across clones and diagnostic injection. The
[policy graph](../docs/engine.md#policy-graph) reads rules-relevant history
from game state.

Every match, authored or not, runs on the world's one catalog
(`cards::content_pack::default_content_pack`): every set-file definition in name
order, so authored setups are decklists over the world pool, not packs.
`PlayerConfig.submitted` (Python: `world="world"`, `managym.WORLD_SETUP`, set by
`Deck.player()`) submits a deck to the installed world: it must pass
`development-v1` admission against the world's supported cards (see [decklist
import](../docs/engine.md#decks)) or reset fails. Fixed setups and tests leave
it unset and run as given without submitted-deck construction checks.
Any other `world` value is rejected: authored content packs are retired.

Mana feasibility and production share typed costs and pools. `ManaClass`
retains each class's spending restriction and spend effect; `SpendingContext`
distinguishes casting, activation and resolving costs. A player's `ManaPool`
keeps, unit for unit, the object that produced its mana (`ManaOrigin`); units
of one class and color are interchangeable, so the oldest is spent first.
Among pooled units of different classes that can pay the same pip, the
automatic payer spends the most specific first (`ManaClass::spend_order`):
mana only some costs can use, narrowest restriction first, or mana whose rider
applies to this cost; then ordinary mana; last, mana whose rider this cost
would waste. Manual payment offers every class in its usual order.

A spell moves to the stack when announced (CR 601.2a). Its stack entry
shows X, kicker, modes, targets and their divided amounts as the caster
chooses them. Payment refers to that entry for the announced targets instead
of keeping its own copy. Permissions, alternative costs and exile links use
the recorded origin. If a board rule, mana ability or cost modifier can
observe the move, the engine checks cast legality, prices and payment
previews on a fork with the spell on the stack. For example, Rubble Rouser
can't exile Tome Blast to pay for Tome Blast's own flashback.

For casts and activations, `Payment` holds the announced operation, its
ordered list of costs still owed and one receipt. Mana abilities happen
before cost payment (CR 601.2g–h). They add mana to the pool without spending
it, so later abilities can read those unspent units. Once mana abilities
finish, the payer can delve a card that a chosen sacrifice or discard puts
into their graveyard. Printed graveyard exiles are chosen after spending
mana, so they can include a card sacrificed for mana. All reserved graveyard
exiles (delve, forage, collect evidence and printed costs) commit in [one batch](../docs/engine.md#delve-exile-batching)
when payment completes. Hand-exile costs (`PaymentCost::ExileFromHand`)
similarly reserve each distinct chosen card on the receipt — keeping cards in
hand and hidden from the opponent through multi-card selection and CR 601.2g
mana abilities — and exile all reserved hand cards together in the announced
cost batch at CR 601.2h (running replacement effects on the hand-to-exile move). The receipt records each paying object, its contribution,
mana spent with its origin and rider, and life paid. The spell, its resolution
and the entering permanent's triggers share that receipt. An activated
ability keeps its own as `paid`.

Waterbend, convoke, improvise and delve belong to the `Mana` component's
`Help` permissions. Delve reserves a graveyard card for {1}. Direct taps
commit immediately. `Game::help_taps` determines what each tap can pay.
Convoke pays a pip of the creature's color or {1}. Improvise pays {1}.
Waterbend taps an artifact or creature for {1} of the waterbend cost. Each
payment that leaves the rest payable is offered, and the payer chooses
(`CostComponent::TapPays`) when a tap has more than one: a white creature may
convoke {W} or {1}, and under Hama's waterbend a creature may convoke or
waterbend {1}; the receipt's `Toward` keeps which. That choice's mode names
the payment, the same in every decision (`TapPayment::mode`): 0-4 one
{W}/{U}/{B}/{R}/{G} pip by convoke, 5 {1} by convoke, 6 {1} by improvise and 7
{1} of the waterbend part. Only payable modes are offered, so they are sparse,
and the choice focuses the permanent just tapped. The pure solver splits a
cost's generic mana into what those taps may pay (`help_obligations`).
Coupled payments keep the whole remaining cost and recalculate legal taps and
delve choices after each step. A direct tap or delve closes the mana-ability
window. On a coupled board, a waterbend payment therefore offers
legal fixed-source `TapForMana` steps so mana production can finish ahead of
waterbend taps; uncoupled boards keep waterbend spaces without extra fixed-land
taps. A creature can still tap toward a cost before being
sacrificed for another part of it. `PrintedCharacteristics.mana_assists`
(`ManaPaymentAssists` over `ManaPaymentAssist::{Convoke, Improvise, Delve}`)
gives a spell those keywords and
`StaticAbility::SpellsHaveAssist { predicate, origin, assist }` gives them
to matching spells using the same casting zone and predicate checks as
`CostSubject::Spells`. Waterbend stays fixed at announcement (CR 601.2f).
`HelpSource::live` derives spell keywords from the current board for both
payment and feasibility search (CR 601.2g–h). Each coupled search visit
uses those permissions for its memo key and available taps. `advance_payment`
records them on the mana component for replay.
The same witness reserves a creature tapped for a colored pip, including
while a nested mana ability is being paid. For example, Airship Engine Room
can supply generic mana while a white creature remains available to convoke
a white pip for Guardian of Vitu-Ghazi. The player chooses convoke, improvise
and delve contributions even with automatic mana payment.

The same mana payment matches either color of a two-color hybrid symbol
(CR 107.4e and 601.2h), and convoke accepts a creature of either color for
that pip (CR 702.51a). Exact floating mana pays without an extra decision.
If different units can be spent, the ordinary mana-spend decision records
what the caster uses. When the half affects the total cost, such as a
monocolored hybrid symbol or a matching colored reduction, the caster fixes
the half before pricing and only sees choices that leave a payable completion.
Printed mana value and colors follow the card.

For each Phyrexian pip or symbol covered by K'rrik, the payer can choose
“Pay 2 life” and keep funding the remaining cost. The engine records the
life on `PaymentReceipt.life` when payment completes. Spells with Compleated or an
entry copy choice also record how many printed Phyrexian symbols were paid with life
to determine starting loyalty (CR 702.150a). A creature of the matching color can also
convoke a printed Phyrexian pip.
[Phyrexian mana and life-for-mana substitution](../docs/engine.md#phyrexian-mana-and-life-for-mana-substitution) ·
[Compleated](../docs/engine.md#compleated)

Spell costs on `PrintedCharacteristics` separate the three Comprehensive Rules
layers:

- **`alternative_costs: Vec<AlternativeCost>` (CR 118.9)** — mutually exclusive
  replacements for the mana cost (`Pay { cost, condition, cast_with }`, `Evoke`, `Bestow`,
  `Sneak`, `WebSlinging`, `Cleave`, `Overload`), plus battlefield grants via
  `StaticAbility::SpellsHaveAlternative`. For example, Force of Negation uses
  `AlternativeCost::Pay` with `PaymentCost::ExileFromHand` and
  `Condition::not(Condition::YourTurn)`; Blasphemous Edict uses
  `AlternativeCost::Pay` with `PaymentCost::Mana({B})` and a 13-creature
  condition; Baleful Mastery uses `AlternativeCost::Pay` with
  `PaymentCost::Mana({1}{B})` and checks
  `Condition::CastWithKeyword(PlayKeyword::AlternativeCost)`; Leonardo, Leader
  in Blue uses `AlternativeCost::Sneak({3}{W}{W})` and checks
  `Condition::CastWithKeyword(PlayKeyword::Sneak)`.
- **`additional_costs: Vec<AdditionalCost>` (CR 118.8)** — mandatory and
  optional additive costs (`Pay`, `Kicker`, `Multikicker`, `Entwine`,
  `Optional`, `FlashSurcharge`, `Replicate`, `Bargain`, `Gift`, `Offspring`,
  `Squad`, `AnyNumber`) that still compose with any chosen alternative (CR 118.9d).
- **`mana_assists: ManaPaymentAssists` (CR 601.2h)** — 1-byte bitset
  (`Convoke`, `Improvise`, `Delve`), plus `StaticAbility::SpellsHaveAssist`
  (scoped by predicate and optional `CastOrigin`, evaluated live at CR 601.2h).

Casting Goblin Bushwhacker under World War Hulk's `NextSpellFree` opens
`PendingChoice::FreeCastChoice` before X and optional cast costs: choosing the
waiver records `CastAlternative::Free`, still asks kicker (recording a printed
`Kicker` occurrence in `AnnouncedCosts`, total `{R}`, CR 118.9d), and never
offers a second alternative such as cleave, web-slinging, or sneak on spells
that have one (CR 118.9a). `CastChoices` enforces that exclusivity with one
`alternative: Option<CastAlternative>` field (`Free`, `Permission`, `Warp`,
`PayCountersManaValue(CounterKind)`, `Cost(usize)`, `TextSwap(Cleave | Overload | Bestow)`),
written only through `CastChoices::choose_alternative`. `Cost(i)` indexes the spell's unified
alternative-cost list (`Game::alternative_costs(object, cast)`): printed
`alternative_costs` followed by functioning `SpellsHaveAlternative` grants in
announcement order, deduplicated by value (CR 118.9a, 601.2b). Accepting an
alternative skips the rest. Printed choices follow in `(tail_choice_rank, slot)`
order, then Casualty and Conspire. If a chosen optional additional cost
introduces X, offer `AnnounceX` before Splice (CR 702.47a). The branch must admit a payable X
at or above `PrintedCharacteristics.x_min`. Stack `has_announced_x` follows
the costs even when the announced value is zero. For indexed choices,
`Game::cast_cost_prompt` resolves the current index once. Both the policy input
and casting use `CastCostPrompt::answer` to get the updated choices and next
step. Splice uses a separate `PendingChoice::Splice` to collect physical cards
in resolution order before revealing them together. For Multikicker, Squad, and
AnyNumber, `PendingChoice::AnnounceAdditionalCount` (slot-addressed,
independent of `AnnounceX`) settles the count immediately after splice and
before modes, targets, and payment, folding single-option counts directly;
`CastChoices.count_announced` (omitted from serialization when `false`)
separates optimistic pre-announcement pricing from an announced zero count.
When a spell's target clause reads `X` (`max_mana_value` or
`exact_mana_value`), `castable_mana_value` probes nonzero `X` and
`legal_x_values` filters out values with no legal target.

`AnnouncedCosts` records printed slots, kinds, counts, and spliced cards
(`AnnouncedCost::Splice { card, revealed }`) separately from `PaymentReceipt`
(using `AnnouncedPrintedCost::AnyNumber` for nonzero `AnyNumber` counts, read
via `AnnouncedCosts::paid_count(AdditionalCostKind::AnyNumber)` and
`EffectValue::TimesAdditionalCostPaid(AdditionalCostKind::AnyNumber)` during
pricing and resolution without setting `kicked`).
A Gift promise costs nothing. The empty list allocates nothing. During casting,
Casualty and Conspire also record the granting object and static ability so the
engine can verify each grant at `SpellCast`, and committed splices record the
revealed hand `ObjectId` while the spell is on the stack (CR 701.20a). Copies,
last known information and permanent entry project announced costs via
`for_copy()`, which drops Casualty and Conspire grants and keeps spliced cards
with `revealed: None` (CR 707.10).

`Game::chosen_alternative` resolves indexed costs and text swaps to an
`AlternativeCost`, which supplies `mana()`, `nonmana()`, `condition()`, and
`keyword()`. `PlayCost::nonmana()` supplies fixed non-mana costs for play
permissions, and `PlayCost::mana_value_payment()` prices life or counters
equal to the chosen spell's mana value. `Game::spell_cost_branches` compiles cost components including
chosen alternative non-mana costs (`PaymentCost::ExileFromHand`,
`PaymentCost::CollectEvidence`, `web_slinging_return()`, `sneak_return()`),
permission extras, mandatory `AdditionalCost::Pay`, announced printed
additional costs iterated from
`AnnouncedCosts::printed()` (with repeated `AnyNumber` hand-exile payments
coalescing into one `CostComponent::ExileFromHand { predicate, remaining, toward }`
requiring `remaining` distinct hand cards), matched `CostGrant` entries for casualty and
conspire, and splice costs. For each entry in `AnnouncedCosts::spliced()`,
the engine reads the first functioning splice ability on that hand object
and applies `CostComponent::for_cast` to its `PaymentCost` before payment can
move the card. Plain spells allocate nothing here. Costs without `AnyOf`
use a single branch.
`Condition::Kicked` and the observed `kicked` bit group Kicker, Multikicker,
Entwine, Optional, Bargain and Gift. Use `AdditionalCostPaid(Bargain)` or
`AdditionalCostPaid(Squad)` to check a specific payment and
`TimesAdditionalCostPaid(Squad)` to count it. Offspring and Gift keep
`OffspringPaid` and `GiftPromised` in the `0.4.x` serialized vocabulary.
`Condition::additional_cost_paid()` returns the same cost kind for each
alias and its `AdditionalCostPaid` form. Evaluation tests
`AnnouncedCosts::paid_count(kind) > 0`.
Stack spells and triggers carrying a nonzero
Multikicker or Squad count expose `StackObjectData.additional_cost_count`
(omitted when zero). Keyword alternatives and marked `Pay` entries record
`cast_with` on the payment receipt without setting `kicked`. Stack copies and
`SpellEntry.cast_keyword` preserve that choice for `Condition::CastWithKeyword`.
Observation, Experience, both policy input layouts, text observations and
Academy read the same value. Catalog `public["cast_option"]` reads
`PrintedCharacteristics::kicked_cost` strictly from optional additional costs
(never alternative costs or flash surcharges). Optional waterbend labels as
`"optional cost"`.
[Spell costs](../docs/engine.md#spell-costs) · [Repeatable additional costs](../docs/engine.md#repeatable-additional-costs) · [Bestow and collect evidence](../docs/engine.md#bestow-and-collect-evidence) · [Splice](../docs/engine.md#splice) · [Casting rules](../docs/engine.md#zone-changes)

Alternative costs (`AlternativeCost::Pay`, `Evoke`, `Bestow`, and keyword return constructors) and
mandatory or optional additional costs (`AdditionalCost::Pay`, `Kicker`,
`Optional`) share the `PaymentCost` vocabulary an activation uses: "sacrifice a
creature" is `Sacrifice`, "exile a blue card from your hand" is
`ExileFromHand` (excluding the spell being cast), "collect evidence N" is
`CollectEvidence(n)`, "discard a
card" is `Discard` (every card in hand but the spell being cast), "waterbend
{X}" is `Waterbend { x: 1, .. }` with its {X} announced with the spell's,
"pay X life" is `LifeValue(Box::new(EffectValue::X))`, owed and announced
even under a mana waiver and sharing one budget with life spent on mana,
optional waterbend is `PaymentCost::waterbend(n)`, teamwork is
`PaymentCost::teamwork(power)`, and an "or" ("sacrifice a creature or pay {3}",
"pay 5 life or pay {2}", "forage or pay {B}") is an `AnyOf` whose way of paying
is announced before targets (CR 601.2b). The forage branch is one `Forage`
component whose step offers a Food to sacrifice or the graveyard cards to exile
(the first commits to three). An activated ability lists its costs in `costs`
as `PaymentCost` entries, which become these components in a fixed order: {T}
is `PaymentCost::source(How::Tapped)` and a loyalty symbol is
`PaymentCost::Loyalty`. Its mana cost stays the separate `mana_cost`, as a
spell's does, because it carries the spending purpose, {X} and the reductions
and increases statics apply. Crew, saddle, and teamwork (`PaymentCost::crew`,
`saddle`, `teamwork`) are the same `TapPower` component, toward `Crew`,
`Saddle`, or `Teamwork`. The payer can finish after meeting the power
threshold, or keep choosing contributors. The selected creatures tap together,
using their power before any of them tapped. A contributing creature can
trigger a `Crews` ability above the crew activation. A saddled Mount carries a
`Modification::Saddled` record until end of turn.
Station
(`PaymentCost::station()`) is a one-creature `Tap` component
toward `Station` that never offers the source; an activated ability's
resolving frame carries its receipt, and the station effect reads the tapped
creature's power from it (`EffectValue::StationAmount`). While the ability
is on the stack, both viewers see the amount used by the counter instruction
before replacements. It follows the tapped creature's power, down to zero,
and uses its last known power if it leaves the battlefield. Tapestry Warden
uses higher toughness for combat damage and station. A Spacecraft's
"N+" lines are static abilities conditioned on its charge counters.

Level up (CR 702.87) is a repeatable sorcery-speed activation that puts one
`CounterKind::Level` counter on `This`, even beyond the last level symbol.
Class levels use `Permanent::class_level` separately (CR 717).

Model each level symbol (CR 107.8, 711) as one `StaticAbility::Continuous`
conditioned on the level counter count. Its granted abilities (layer 6) and
`SetBasePt` (layer 7b) share the permanent's entry timestamp (CR 613.6–8).
For example, [Hexdrinker](cards/data/mh1.json) with eight counters is a 6/6
with protection from everything. Dress Down removes the symbol before either
part applies, leaving a 2/1 with all eight counters until Dress Down leaves.

Elvish Refueler lets you reuse a spent exhaust ability during your turn
until you begin your first exhaust activation. The turn record counts the
announcement before costs. A previously used exhaust mana ability cannot
fund the activation that closes this permission.

The automatic payer funds the mana component with mana. Both payment settings
let the player choose objects for crew, saddle, station and other costs,
contributions for convoke, improvise or delve when mana alone falls short,
and whether to spend life on a pip. Waterbend taps are automatic.
Spending is a native unit/class decision whenever receipts or remaining pools
differ, including generic colors, restrictions, riders and combat expiry. Each
offer can complete every saved payment. Partial spending, nested activation
fees and their saved caller survive exact forks and Command replay; the spell's
receipt excludes those fees. Academy and policy inputs expose the same choices.
Chosen-color mana abilities pay their activation costs before their
immediate output decision. `Game::characteristics` derives battlefield grants;
those granted mana abilities never become activated stack objects. Waterbend
taps are cost payment, not tapping for mana. Ward and the legend rule use the
layered view, where the legend rule reads `is_legendary`.
Permanent observations also read characteristics there
(`tests/cards/observability.rs` classifies each field as layered or printed
by definition).

Counter placement history checks creature status after counters are placed,
including on entry (CR 122.6). The board scan tracks whether battlefield
or command-zone statics or active effects can add or remove the creature type
(CR 613.1a, 613.1d). Copies can do either. History uses the live object's
type when it cannot change in the relevant direction. For example, animating
a land still lets a mass placement count printed creatures without rebuilding
the layer board for each one.

Layers and payments share `compiler::facts`. Within a `FactMask`, characteristic
reads order layer instructions, zone selectors track what can change during
delve, and revision bits determine when to evict the board. A granted ability
can invalidate a cached result without changing the order of the grant itself.
Independent pool and tap writes retain the board and fixed activations.
Dynamic activation outputs and costs refresh separately.

The compiler records each printed face's payment dependencies. Entry choices
that fix mana output, edited faces and changed abilities use the same analysis
on their live characteristics. The board combines these dependencies before
deciding which keyword grants matter for payment. For example, tapping a
creature to give it indestructible matters if a mana ability counts
indestructible creatures. The finished profile keeps the resulting reads and
a `PaymentMask` of rules that can affect payment.

While the ability layer reads one unchanged board,
it remembers the last simple card-type threshold it checked. Copies of
Hallowed Haunting reuse the seven-enchantment result until a different
controller, card type or count replaces it.
Each grant still applies in dependency and timestamp order. During a batch of
power and toughness modifiers, Dollhouse of Horrors tokens with the same
controller share one Construct count. The next batch counts from its updated
board. Source-relative counts use each source separately.
On an unchanged position, Voldaren Estates controlled
by the same player share one Vampire count. A discount that reads its source
checks that source separately. Trigger kinds follow raw layer dependencies. Immutable
scans use `layer_views` (or `characteristics_many` when activation finalization
is needed), preserving caller order and validating the shared board once in
debug. Singular reads retain their cache checks. Opt-in `benchmark`
instrumentation attributes board, clone and dependency work without adding
counters to ordinary wheels.

A resolving spell remains on the stack until the zone-move authority commits
its departure. A spell cast with flashback carries that choice onto the stack.
A Zombie cast from the graveyard with Zul Ashur pays its normal cost, enters
the battlefield on resolution and returns to the graveyard if countered.
With Muldrotha in play, you can choose which permission casts the Zombie.
Casting through Muldrotha spends its creature allowance for the turn, even
if the spell is countered. Using Zul Ashur leaves that allowance available.
The zone-move authority applies flashback exile replacement and captures
cast provenance before removing the stack object. Do not remove spells early in
countering or finalization. Copied tokens detach immutable characteristics from
the source definition, retain its semantic identity, and expose their actual
legendary status in observations; canonical hashing includes their copied data.

Thousand-Year Storm counts earlier instant and sorcery casts by its controller,
including spells cast before it entered. Each copy offers its own target choices.
If the original was countered, the copy takes the spell's last targets, mode and X.
Keeping a target with ward triggers ward for the copy.

With Divine Resilience, paying kicker changes how many creatures you can
target. You can cast it kicked with an empty battlefield. Charming Prince can
exile a creature you own that an opponent controls and return it under your
control at the next end step. Affectionate Indrik's controller chooses its
opposing target when the ability goes on the stack and decides whether to
fight when it resolves.

For Deadly Brew, the active player chooses which eligible permanents to keep
first. Both players finish choosing before the sacrifices happen together.
If you sacrificed one, you can return another permanent card in your graveyard.
Tribute to Hunger uses the toughness the creature had just before its sacrifice,
including temporary bonuses.

Resolving optional costs use `Effect::OptionalPayment` and `PaymentProgress`.
Their [ownership and authoring contract](../docs/engine.md#resolution-contracts)
covers mana, life, player counters and waterbend. Esper Sentinel uses `PaymentCost::GenericMana`
to read its power as the trigger resolves.
For [repeatable mana costs and X](#manual-mana-sources),
the payer chooses an affordable count or declines. A `WhenYouDo` trigger
retains `TimesPaid` or X. `TargetRequirement.total_mana_value_at_most` bounds
the whole chosen clause, including retargeting. Named searches retain native
permission to inspect the searched zones only during the instruction. Semantic
capture uses that permission too.

Mana offers and waterbend use the same [payment solver](src/flow/mana/problem.rs)
as automatic payment. The action mask asks whether payment can finish after
each choice. Automatic payment follows an ordered witness. `Decision::ManaUpfront`
reserves the source and retains the parent decision and frame.
[Choose X](#manual-mana-sources) before paying an inline mana
ability's upfront cost. Once payment finishes, tap, life and sacrifice costs
commit and the player chooses the output colors.
Mana abilities do not create stack objects. A delayed mana trigger such as Molten Tide joins the
same planner and production path through cleanup. The initial fixed-source witness keeps source order;
[automatic source preference](#automatic-source-preference) selects the taps.
A nested automatic prefix considers concrete pool remainders and the parent's
completion.
An announced mana ability keeps its priced cost and rules text even if its
source loses the ability during payment. It reserves the source’s owed tap,
counters and sacrifice through nested decisions. Its unpaid life fee
follows its mana, including when a spending decision holds the announcement.
Mana output reads the board after all activation costs and their replacements
resolve. Bloom Tender adds one mana per distinct color among its controller's
permanents, using their effective colors. If none have a color, it produces
zero mana and no mana abilities trigger from that tap.
Bloom Tenders sharing a controller read one color union per layer board.
An output restricted to matching permanents checks its predicate at each use.
A sacrificed source keeps its entry choice for output that depends
on its chosen color or type. A non-mana activated ability carries its
announced X and reduced mana cost through targeting and payment. The same
ability goes on the stack even if paying mana ends the effect that granted
it or shifts its index on the permanent. Card activations also check that
the card remains in its activation zone.

For a single mana cost without reservations, help taps or life substitution
on an independent board, the engine first checks the pool and the scanned
total from untapped fixed sources (CR 601.2g–h). If they fall short, only
an allowed mana ability can make up the difference.

For other independent affordability checks, the engine builds an index
of equivalent single-unit taps. One permanent has one unit of capacity,
whether it can make several colors or can tap for convoke, improvise or
waterbend instead. Pooled units and tap classes are matched to the owed pips,
including hybrid colors and restrictions on what each unit can pay. When
checking a particular tap, the index subtracts it from its class. For a
counted tap cost, eligible members of the same class share one check, and
each tap can pay the counted cost or produce mana. Taps like Molt Tender's
share the graveyard cards left after reserved exiles. If a permanent can
also tap for free and the exile abilities pay different sets of pips, the
engine checks the competing uses by exact search.
[Collect-evidence](../docs/engine.md#collect-evidence-mana-abilities) and
[forage mana abilities](../docs/engine.md#forage-mana-abilities) also require
exact search because each Food or graveyard card can pay only one cost.
Priority windows and exact search forks share each player's unreserved
sources and their index.
On a board where every mana ability requires tapping its source, the scan
also counts the most each permanent can contribute in mana or a waterbend
tap. An independent payment that exceeds this total plus the ordinary mana
pool can skip building the index. Saved mana outputs still count toward
their caller's payment. Each payment applies its own reservations.

Fixed mana scans track the state read by the layer board and mana trigger
predicates. A step, combat, life, or opposing tap change preserves the scan
unless it affects those reads. Tapping or untapping a source always clears
its controller's scan. Dynamic activations require a rescan even when
currently unavailable, since a turn or stack change can make them legal.

The matcher can prove a payment with the sources it understands. It can reject
a payment only if its supply accounts for every way to fund it. For effects
like Supportive Parents, the eligible untapped creatures divided by the
number of taps per activation cap the extra single units of mana. If even
that many units cannot fill the shortfall, the matcher rejects without
trying tap combinations. A match that needs this bound still goes to exact
search, since the same creature may also be needed elsewhere. A filter adds no
new way to fund an unpinned payment if the same permanent can tap for any of
its single-unit outputs for free under the same or weaker spending restrictions.
A prospective activation reserves its own tap, if any. Its output can fund
the caller, never its own fee. The two costs keep their own spending
restrictions, and an already pending output follows the same rule. Fixed-only
queries omit activated abilities and help taps. A nested automatic prefix can
still use abilities after its first spend, so the fixed-only index answers
only single-spend prefixes. Unsupported shapes still use exact search.
A coupled payment uses native transitions to prove that a sacrifice reaches
the graveyard or another cost changes the board.
Once those transitions are done, its feasibility check can count the full
output of an independent fixed tap, including mana multiplied by Nyxbloom
Ancient. Counting the bundle uses up that permanent's tap. For a free tap
with several output modes, one unit of any offered color can prove
affordability. If the payment needs more from a mode or needs a different
use of a committed tap, the exact solver checks those choices.

For a single mana spend, an executable match expands to concrete taps and
modes, spending from the pool first. The fixed-only automatic payer keeps its
source-order seed for choosing which lands to leave open. Saved callers and
other ordered costs still use exact witnesses. Debug builds compare indexed
affordability on small boards with the exact search.

Before searching tap orders for Avatar Kuruk's Waterbend `{20}`, the planner
counts spendable pooled mana and each untapped permanent's larger contribution.
A creature that taps for two usable mana can contribute two mana or waterbend
for one. A shortfall rules out the activation only when the rules on both
seats keep the payer's supply from growing. Ozai's changing keywords,
Gran-Gran's spell discount and Ty Lee's untap-step restriction preserve that
ceiling. A mana ability that becomes available after another tap requires an
ordered search.

Payment search tracks an object's untapped resource, presence and used limited
abilities separately. Counted tap costs select distinct untapped matching
permanents through ordinary SelectCard decisions; The Cabbage Merchant can
activate twice by tapping four distinct Foods without tapping itself. Each
selected tap stays reserved and unavailable to nested costs or waterbending
until the chosen costs commit. Pending tap counts use the continuation mode
field; source and ability retain their usual joins. Single-object costs keep
their serialized definition shape.
Every registered mana ability must consume a finite resource. Search bounds
count repeatable outputs optimistically. For abilities that exile graveyard
cards, the cheapest exile cost limits how many can activate. The bound takes
the largest contributions first, without changing the order in which the
engine tries sources and output modes. Every accepted payment still requires
an identity-preserving witness with explicit tap choices. Every saved counted-tap
cost must retain enough present, untapped candidates throughout the search;
production and spending cannot restore a consumed resource. The whole-payment
bound counts only outputs a pending cost could spend and takes the maximum of
competing uses of one tap. A separate conservation bound counts every mana
class and the net gain after future activation fees; saved outputs stay gross
supply beside their explicit unpaid costs. Restricted mana can therefore seed
a filter without being mistaken for mana the parent can spend. The color-set
bound applies the same supply to every set of owed colors, so one "U or R"
source cannot cover `{U}{R}`. Search
memoization shares feasibility across interchangeable sources (including
membership in every counted-tap set), while retaining source order and exact
identities in the first witness. An immutable branch state also serves as its
memo key; canonical permutations copy only when resource order changes.
The per-cost optimistic pool projects allowed classes onto color counts after
taking each class's output-mode maxima, without copying restriction metadata.
The source scan ends as soon as the usable total and projected colors cover
the cost. Later sources remain available when the search builds its witness.
Concrete pools retain their exact classes throughout execution and search.
Spending alternatives are explored only after the pool covers the whole current
cost; a partial spend cannot interleave production, and its remaining pool must
cover the unpaid pips before saved callers are checked.
Repeated lands therefore contribute resource
counts instead of all identity subsets. A search checks the color-set bound at
its root and keeps identity keys until it has expanded 16 states; only then
does it classify the sources and apply both to every state, so ordinary small
payments pay nothing for them. Distinct
source behaviors, overlapping tap sets, nested obligations and concrete pool
remainders can still make exact search combinatorial; there is no general
large-board work limit or truncation of legal payments. The
[stress states](../docs/development.md#stress-states) measure payment and every
other engine layer on large duplicative and large diverse boards; run them when
changing this search.

Each Game caches at most 64 searched queries in FIFO order, retaining negative
answers and complete first witnesses. Exact keys include ordered source
identities and capabilities, tap resources, pool classes, payable life, ordered
caller obligations and source policy. Forks own independent FIFOs but share
immutable entries, source lists, output alternatives and tap-candidate lists.
Reservations detach source lists on writes. Debug builds recompute every hit.
The cache stays outside hashes and observations.

A cached board profile (`PaymentMask` and `BoardArithmeticProfile`) identifies
when a payment step can change a later cost, what mana an ability produces, or
whether it can activate. For these interactions, coupled search tries activations,
taps, delve reservations and choices on game forks. Once the player has chosen
the objects for an activation, the fork tries to pay its fee from its own mana
pool before scanning sources.
The fork can finish with the pure solver once its remaining sources suffice.
The search remembers failed payment states within the query. Its key includes the
remaining obligations, board resources and continuation. Each branch tests
one representative of interchangeable sources or graveyard cards.

Delve alone uses the pure solver and its shared `PaymentCache` with the
unreserved graveyard count. In coupled search, the solver tries one delve
candidate per group. Only a pending graveyard shortfall splits the candidates
into groups, according to whether each card matches the printed exile cost.
The decision still offers every legal card.

Kessig Wolfrider can activate with two cards in the graveyard, two Swamps
and a ready Clone copying a Sculpture Treasure. The Clone supplies the red
mana and becomes the third graveyard card. When checking whether a mana
source or color is legal on a board with this shortfall, the search tries
an output that covers a missing pip first. Each offered choice still needs
a complete payment. When several Clones can make that payment, the engine
checks one activation for copies that the rules and the remaining costs
treat as interchangeable. Each physical source keeps its place in the
offers or their aliases. Reserving one Clone for another cost or redirecting
its death to exile keeps it separate. Executable payment plans keep their
canonical order.

Web-slinging checks the tapped-creature return together with mana and life
at cast admission and after each proposed payment. A mana ability, teamwork,
convoke, or waterbend can tap the creature that will return. Bargain or a mana
ability can sacrifice a creature only if the return remains payable. Suburban
Sanctuary offers only colors that leave a way to finish. On an ordinary board,
a tapped creature that no payment competes for lets the pure solver handle the
remaining costs without forking.

When Paradise Druids pay for Grim Tutor, each Druid appears in source order.
The engine reserves one Druid’s tap and matches its possible outputs and
the remaining tap classes against the spell’s cost. Interchangeable Druids
share the answer. If another mana ability needs a creature with hexproof,
tapping the last untapped Druid can disable it. The engine then checks each
activation on its own game fork.

Bleachbone Verge can tap for white if you control a Plains or Swamp. With
a Swamp in play, you can pay `{W}{C}{C}` by sacrificing Crystal Vein for
`{C}{C}` and tapping the Verge in either order. The pure solver handles this.
Without the Swamp, suppose a continuous effect makes Crystal Vein your only
Plains. The engine now checks both orders on game forks and offers only the
Verge first.

The engine checks which departures can change what a mana ability produces
or whether it can be activated, both initially and when resuming
`Decision::ManaUpfront`. Cascading Cataracts still offers the same color
combinations when a land leaves. For conditions that count permanents you
control, the engine checks types, subtypes, supertypes and colors after
applying layers, and can combine these counts with a check for whether the
source entered this turn. A sacrifice requires exact search if the permanent
matches a count or supplies payment rules, or if the engine cannot narrow down
a condition such as Fanatic of Rhonas's power check.

For example, at 4 life with Tarnished Citadel, The Great Henge and a damage
replacement that adds life gained this turn, only Citadel first lets the payer
finish at 1 life. If paying opens `Decision::OrderReplacement`, the payer sees
only orders that can complete the payment. An opponent keeps every choice,
so the payment must succeed in every order the opponent can choose.
`skip_trivial` takes a sole completing order. Outside a payment, all
replacement orders remain available.

Automatic-prefix searches start at the fewest taps whose largest fixed outputs
or waterbend contributions could cover the pool shortfall, conservatively
ignoring colors and tap competition. The cache and lower bound preserve complete
choices and first witnesses; neither substitutes a fallback for an infeasible
payment.

The same cast restriction checks priority offers and casts made during
resolution. Split second and combat-wide prohibitions leave mana abilities
and trigger placement available. A free cast still owes cost increases and
additional costs.

A `ManaRestriction::Only` matches spells or activated abilities by predicate.
Activation predicates can restrict the source's card types and subtypes or
require an equip ability. [Authoring spending restrictions](../docs/engine.md#mana-spending-restrictions)
`ExceptNonartifactSpells` is a Powerstone's exclusion and
`ExceptSpellsFromHand` is Heartwood Crafter's. Every cost carries a
`SpendingContext`: `Cast` with the spell's announced subtypes and types, the
zone it is cast from, and a `no_mana` flag set at the cast gateway when the
spell has `StaticAbility::CantSpendManaToCast`
([No-mana casting restrictions](../docs/engine.md#no-mana-casting-restrictions));
`Activate` with the source's zone, a snapshot of
its card types and subtypes, and whether the ability is an equip ability; or
`Resolving`, which only exclusions admit. `SpendingContext::admits` checks
both ordinary and restricted mana through one gate so a `no_mana` cast admits
no mana units while leaving zero-cost casts, convoke, delve, and life
substitutions intact.

The viewer's `restricted_mana` field covers Lesson spells,
Lesson or Shrine spells, Ally spells or abilities of Ally sources, and
Powerstone mana. Other restrictions appear in `pooled_mana_classes`, along
with spend effects and non-step expiry. Each player node in the policy
graph carries a program for the complete mana pool.
When the match reads mana producers, the board and policy graph also report
the visible sources of floating mana and their remaining amounts. Source
amounts are part of the same pool total.

`Env.capture_decision(viewer, history_capacity=0)` supplies atomic decision capture
v7 with the schema-8 semantic Observation, native continuation frames, bound
public card characteristics, visible object joins, authorized opponent hand
references, content identity and optional public history v1 (0 disables it
and 1..32 admits a chronological suffix). Its SHA-256 covers
all fields except the digest itself using recursively key-sorted compact JSON.
`DECISION_CAPTURE_VERSION` owns this aggregate's inclusion/order/digest contract;
`SEMANTIC_DECISION_VERSION` owns embedded schema 8. Historical captures retain
their original schema; w14 deliberately changes the current action contract.

The opaque native capture binds an Env and reset generation. Use
`execute_captured_command_json(capture, command_json)` for atomic origin and
current-digest validation plus ordinary semantic execution. Portable capture JSON
is evidence, not execution authority; clones need their own live capture.

Frozen viewer JSON omits continuation frames. To reconstruct a complete
stateless policy observation, use
`Observation.from_json(viewer_json, continuation_json=frames_json)`; the frames
pass through the same canonical validator as retained decision captures.
Neither input creates an executable decision binding.


Set `VectorEnv(..., threads=4)` to use the calling thread and up to three
workers for each parallel call. Workers handle contiguous active slot ranges
and finish before the call returns. The default is one thread, and the maximum
is the number of streams. The same seed gives the same game and roster draw
in each slot regardless of thread count.

For buffered stepping and slot loading on `VectorEnv` or `RecordedVectorEnv`,
call `set_step_outcomes(state)` with separate writable arrays for
`rewards` (float64), `terminated`, and `truncated` (uint8), each with one entry
per stream, then use `reset_all_into_buffers`, `reset_each_into_buffers`,
`step_into_buffers`, `step_isolated_into_buffers`, or
`load_slots_into_buffers`. Masked steps leave inactive games untouched and
clear their outcomes. Read chooser views with `decision_observations(mask)`.
Isolated stepping reports the failed slot and keeps every successful sibling.
A rejected slot load preserves the prior games, step outcomes, and fresh seed
schedules. Rust callers using `load_slots_into`
own any side effects their write callback made before it returned an error.
Action-capacity bounds raise `managym.ObservationCapacity` when an offer exceeds
the caller's `max_actions` under `action_overflow="error"` (`policy_action_count`).

The v11 flat-layout bindings (`ObservationLimits`, `ObservationLayout`,
`observation_layout`, `ObservationBatch`, `encode_observation_batch`,
`ObservationRead`, `record_vocabulary`, `decision_memory_names`,
`unrepresentable_state`, and flat-layout methods on `VectorEnv` and
`RolloutPool`) were removed in `0.4.0` ([release notes](../release/v0.4.0/NOTES.md)).

The presentation context and text capture derive from the same typed frames;
portable schema-8 viewer JSON is validated by the native observation types.

Confiscate changes control for as long as it enchants the permanent. Harmless
Offering targets both the opponent and the permanent being given away. Control
effects apply in layer 2. When one ends, the remaining effects determine who
controls the permanent. A change removes it from combat and preserves its tapped
state. Observations and wire projections carry `entry_controller_id` when a
permanent's current controller differs from its CR 110.2 entry controller. A
blocked attacker keeps its `blocked` flag even if its last blocker changes
control or phases out and leaves combat.

`Game::object_pt` reads contextual power and toughness in every zone: the layered view on
the battlefield, and characteristic-defining abilities with the spell's
controller or card's owner elsewhere (including outside the game). Zone
filters evaluate `CardPredicate` through `object_matches_predicate` with an
`Asker` that identifies the ability source, resolution frame, or source-free
rules operation. Printed-only matching belongs to structural definition
checks and private layer stages. [Predicates](../docs/engine.md#predicates)

“Look at the top N cards” uses `Effect::SelectObjects` (card JSON `"SelectCards"`) from `LibraryTop`. Its effects
move `Selected` and `Unselected` cards to their printed destinations.
`Effect::look_at_top` covers cards such as Cartographer’s Survey that put
the remainder back in the library. Scattered Thoughts puts it in the graveyard.

When several cards go to the top or bottom of the same library in a chosen
order — from the library, from another zone (such as Stillness in Motion from
the graveyard), or from a mix of zones (such as Doomsday) — `OrderLibrary` asks
the owner for the first card to draw, then the next (CR 401.4). Public library
positions for those placed cards clear before `OrderLibrary` opens while
`known_decklist` retains any public-zone printings, so opponent observations and
sampled worlds reveal no rank. `BottomRandom` shuffles the cards onto the bottom. Bottom ordering exposes the
remaining inspected cards to the chooser. Surveil uses the same decision for
cards kept on top and keeps the chosen prefix private. The obligation codes
are 27 for top order and 23 for bottom order. For top order, the mode gives
the committed prefix length.

During [resolution](../docs/engine.md#resolution-contracts), `run_execution`
finishes the active frame's event batch before exposing the next decision.
Scry and Surveil wait for every partition and ordering choice. Their completion
events fire before the caller resumes. The affected player chooses replacement
order (native obligation code 29). The engine rechecks applicability after
each change and commits the batch together.

Entry replacement filters apply continuous effects to the proposed permanent
while battlefield counts still describe the position before the batch.
At night, copy choices precede the daybound face check (CR 616.1c–d).
The engine reads daybound on the prospective entrant after each replacement,
including counters and continuous effects that grant or remove the ability.
A card entering transformed has undergone zero transforms.
With seven Phoenix Fleet Airships already in play, the eighth enters untapped
under an opponent's Authority of the Consuls. It is a creature on arrival,
so Authority gains its controller one life. A copy put onto the battlefield
attacking by Krothuss uses that arrival type to choose its defender.
With four red devotion, Purphoros, God of the Forge likewise enters untapped
under Authority (CR 614.12). Its own `{R}` brings devotion to five on arrival,
so it triggers Authority and can enter attacking (CR 508.4).

A mana ability that requires a sacrifice retains its output and parent payment
through any linked entry choices. The caller resumes without paying twice or
opening priority. A pending state-based action also waits for its decision
before priority can pass.

Without a caller, immediate batches decline optional replacements and return
`AgentError` for mandatory choices. Turn draws propagate errors through
`Game::step`. The fixture helper `Game::draw_cards` stops drawing on failure.

Sacrifice facts match their pre-move subjects after replacement choices and
before any batch member leaves. Trigger placement still waits for resolution.
Policy inputs link visible results and proposals to the resolving program.
Each frame that reads a departed object carries its last-known snapshot.
Catalog-matched copies use a definition reference and ordered exceptions.
Decision context and capture render text with the same projection.
See [relations and facts](../docs/observation-and-model.md#relations-and-facts)
for the distinction between current state and a lasting effect.

A permanent's `damaged_permanents` lists the live permanents it dealt damage
to this turn. Multiple hits on one recipient give one entry. Either permanent
leaving and returning breaks the relation. Both viewers get the public
permanent IDs in the observation and Academy frame.
A permanent's `crewed_vehicles` lists the live Vehicles that exact
permanent tapped to crew this turn (CR 702.122a), recorded when the crew cost
is paid, so a countered crew ability still counts (CR 702.122d). Either one
leaving and returning breaks the relation (CR 400.7);
`TriggerSubject::CrewedByThis` reads it.
A permanent's `saddled_mounts` is the same relation for saddle costs (CR 702.171c),
kept apart from crew; the `saddled_source_this_turn` predicate reads it against the
asking Mount's exact appearance, so a blinked Mount or saddler starts over.
For combat damage to a player, `combat_damage_to_players` lists the seats hit
by that exact source this turn. An activated ability on the stack retains
this information when its source leaves. Steel Hellkite checks those
players’ current nonlands and their mana values when its ability resolves.
Each Hellkite can activate once per turn, including for X=0 before any hit.
Each combat hit on a player also snapshots its source as it dealt the
damage (CR 510.2) in `TurnState.combat_hit_sources`.
`Condition::DealtCombatDamageBy { who, source }` matches that snapshot, so
Blitzball's legendary attacker still counts after it dies or loses legendary
status (CR 608.2h), and a creature that becomes legendary later does not. The
damaged player's `combat_damage_sources` shows each source's definition (none
face down) and legendary status then.

Arcanis's activated ability and Avatar Destiny's death trigger both use
`ObjectSelector::This`. Arcanis must still be on the battlefield and phased
in when the ability resolves. Avatar Destiny's trigger can return the Aura
from the graveyard when its enchanted creature dies.
[Source identity](../docs/engine.md#source-identity)

An effect on the enchanted or equipped permanent uses `ObjectSelector::Attached`.
It reads the attachment at resolution. If the source left in response, its last
known attachment identifies the exact permanent it last enchanted or equipped.

`Effect::SelectObjects` (card JSON `"SelectCards"`) snapshots eligible exact objects from its selector, retains min/max
cardinality across choices, and runs the chosen effects in a child scope with
`ObjectSelector::Selected`. `CardsThisWay` names the scope's latest mill/discard
result independently of a later `Move`. A mill instruction tracks only the
cards that arrive in public zones (CR 701.17c). A discard tracks committed
discards including public-zone replacements, while cards put into a hidden zone
unrevealed have undefined characteristics for predicate filters and counts
(CR 701.9c). Sphinx's Tutelage repeats with
the same opponent target when two nonland arrivals share a color, including
cards redirected to exile. The caller keeps its instruction results while
selection effects run. Mill, optional discard/draw and basic/tutor searches use
ordinary `MillCards`, `If`, `SelectObjects` (`"SelectCards"`), `DiscardCards`,
`Move` and `ShuffleLibrary` composition.
An unrestricted `Effect::search_for_card` requires a choice while the library
contains cards. Rune-Scarred Demon uses an unrevealed move into hand. Micromancer
reveals the chosen card, which gives both viewers knowledge of it in hand.
`ObjectSelector::Zone`, `ZoneOf`, and pure-zone `Union` selectors (such as
Doomsday's library and graveyard search) record source-zone/predicate provenance
(`SelectionDomain::Zone` for one zone, `SelectionDomain::Zones` serialized under
`"zones"` for two or more distinct zones). Picks remain private from viewers who
cannot inspect every searched zone, and both hidden-world materializers refresh
unknown hidden-zone subsets throughout saved callers and child scopes while
accounting for public-zone matches and preserving cardinality and exact
viewer-known choices. Restricted partial
selections exclude incompatible count worlds. Foretold assignments use the same
subset constraints: exact weights count only compatible ordered fills, and the
materializer samples that conditional measure. Commitments are captured before
zone reassignment, so a sampled face-down slot cannot erase an earlier selection.
Frozen count-only belief samplers reject these additional constraints before
inference. `ObjectBinding` carries exact appearance, captured zone/predicate and
per-seat exact knowledge through waiting, queued, placing, stack and resolving
trigger lifetimes. Both samplers use one assignment across those captures and
active selections; known exact captures remain fixed, and departed appearances
never follow a later object. Capturing `Moved` uses its new zone. This binding
provenance is canonical state, independent of viewer-safe reference projection. Library inspection exposes membership in stable definition/object order,
never draw order. Prospective battlefield entrants are public during replacement
choices and remain pinned in both samplers.

At opponent priority, hidden-world sampling deals uninspectable manifested
printings from the same pool as hidden hand and library cards. A pending spell
keeps its battlefield target and that target’s exact appearance across deals.
The controller can still inspect the printing in the sampled world. Restoring
the original snapshot restores the actual printing.

`Effect::Move.library_end` states top/bottom placement without a shuffle; its
placement commits before linked returns can pause. Pure in-library moves order
immediately; moves that bring cards in from other zones defer CR 401.4
`OrderLibrary` until the `EventBatch` completes so surviving arrivals and
in-library cards share one ordering decision per owner. `put_in_library` authors that
operation, and `ShuffleLibrary` can follow after all child work. Ordinary `move_to`
retains shuffle-into-library behavior. Search instructions that shuffle and put a
selected card at a library end (CR 701.24b — `Cruel Tutor`, `Campus Guide`,
`Loyal Tutor`, `Old Thrush`) use `Effect::ShuffleAndPlace`
(`Effect::shuffle_and_place(what, end)`) instead of sequencing `ShuffleLibrary`
before `put_in_library`: it excludes the selected card from the shuffle and
places it at `end` before standing top-of-library visibility refreshes, so
continuous top-reveal effects such as `Melek, Izzet Paragon` never observe an
intermediate random card beneath the placed card and an already-on-top card
keeps its appearance live (an empty selection shuffles the whole library). See
[Zones](../docs/engine.md#zones) for library reveal and shuffle appearance
boundaries (CR 701.20a, 701.20d, 701.24b). Shared selection has obligation code
28; retired codes 5, 6 and 7 keep their historical meanings.

`SuspendedResolution::continuation` walks retained frames and decisions root first;
observation projection and hidden-world sampling share that chain for caller
ancestry and inspection permissions.

### Indistinguishable objects

When several legal actions in one decision differ only in which of several
interchangeable objects they name, the engine offers one action for the
class and keeps the first in its existing emission order. Every consumer —
policies, search, Python callers and Academy — sees the shorter action space:

- **Hand plays and discards.** Two identical unpinned Forests in hand with a
  land drop open yield one `PlayLand`; two castable copies of the same creature
  card yield one `CastSpell`. Discarding one card from a hand of two identical
  unpinned cards folds to one action and is skipped under `skip_trivial` with no
  prompt.
- **Mana taps, targets and costs.** Paying `{1}{W}` manually with Kyoshi Village
  and three identical untapped Plains offers three actions instead of five (see
  [manual mana sources](#manual-mana-sources)); floating mana with eight
  identical untapped Forests offers one `TapForMana`. Targeting a creature an
  opponent controls among three identical unreferenced tokens offers one
  `ChooseTarget`, and paying convoke, sacrifice, discard, crew, exile or delve
  costs with identical copies offers one choice per class.
- **Combat.** Attack and block declarations ask about one creature at a time.
  After one creature declines to attack (or block), later indistinguishable
  copies in that declaration are not offered that choice, so their forced
  decline is skipped — three identical tokens produce four attacker-count lines
  (0, 1, 2 or 3) instead of eight yes/no paths. Indistinguishable attackers
  with the same defender and no blockers yet fold to one `DeclareBlocker`
  target.
- **Distinguishing state stays separate.** If one of two Forests is enchanted,
  targeted on the stack or carries a counter, or if one of two identical cards
  in hand or library is pinned by a reveal (`ObjectBinding.known_to` or an
  active library reveal), it stays in its own class and keeps its own offer.
  Turn-history differences fold only when no card in the match can read them:
  two identical Forests where one was tapped and untapped earlier this turn
  fold into one `TapForMana` offer when neither decklist nor sideboard reads
  first-tap-this-turn, and stay separate when Captain America, Living Legend is
  in a player's decklist (even while still in hand) or when the opposing
  decklist is closed.

Action and target folding use the chooser’s view of draw history. For example,
a Duress caster who cannot see which copy was drawn gets one offer for two
copies of the same spell in the revealed hand. Selecting either copy discards the first in emission
order. With a draw-history reader such as Sylvan Library, the owner and anyone
controlling the owner get separate offers for held and drawn copies. The rules
query `Game::interchangeable` also distinguishes them.

Two objects in the same zone (or outside-game sideboard entries for
`LearnTakeLesson`) are interchangeable when all of the following hold:

- **Same object state.** Same zone, owner, controller, definition, object kind
  and form, neither face down, and — on the battlefield — equal layered
  characteristics and permanent state. A settled permanent's `spell_entry`
  compares whether it was paid, its grant-stripped announced cast costs, its X
  value, the zone it was cast from, and its cast keyword.
  Plain non-creature, non-animating lands ignore summoning sickness; creatures,
  non-lands, and self-animating lands (such as Soulstone Sanctuary) compare it.
  Per-object history facts are checked only when gated in below.
- **No match-pool reader for differing turn history.** Per-object turn-history
  fields on `Permanent` and `TurnState` — tapped this turn, dealt or taken
  damage this turn, counters put this turn, attacks, crewing, turn of entry,
  damage pairs, combat-hit sources, graveyard arrivals, discards, draws, and
  graveyard order —
  distinguish two otherwise identical objects only when a card in the match's
  card pool can read that fact. The pool covers both rosters, sideboards, and
  definitions they can create (named tokens, back faces, and meld results), so
  a reader still in a hand keeps objects distinct before it is cast without
  inspecting private hands. Self-only checks (`power_up` reading turn of entry,
  `Condition::SourceDealtCombatDamage` reading lifetime combat damage, and
  source-scoped counter checks) additionally check the candidates' shared
  layered abilities, so a single `power_up` card in the pool does not stop
  plain lands from folding across turn of entry. Under a closed opposing
  decklist, history reads are conservative except graveyard ordering, which
  enables only from a public rule (`closed_graveyard_order`) or publicly
  declared cube/pool — never private submitted cards — so ordinary and legacy
  closed recordings retain their original folding and action indices.
  Always-active legality
  fields (such as `loyalty_activated_this_turn`, `ability_history` for spent
  abilities and scoped chosen modes, `control_differs_from_entry`, `casts`, and
  per-turn ability use or resolution counts) remain unconditionally compared.
- **No live rules reference.** Neither object is named anywhere in live rules
  state outside its own zone slot, its own record, or the current decision's
  candidate list (already-chosen targets or selections still distinguish them).
  Historical logs and a settled permanent's payment receipt do not distinguish
  objects. After a spell leaves the stack, a trigger that checks where its
  mana came from still distinguishes the lands that paid for it. A trigger
  that only copies the spell keeps its targets and choices and allows
  equivalent lands to share a payment offer.
- **No layer-ordering timestamp or hidden identity.** Face-down objects never
  fold in any zone, and battlefield permanents carrying an unrevealed
  [secret choice](../docs/engine.md#secret-permanent-choices) never fold for
  either seat (so multi-copy target offers never leak whether two copies chose
  the same value). Battlefield permanents with any keyword counter, or with
  a layered static ability (printed or granted) that does more than grant
  their own triggered ability, never fold; equal ordinary counters (such as
  three tokens each carrying one `+1/+1` counter) still fold.
  Hand order and card `incarnation` are not distinguishing; graveyard order is
  distinguishing only when graveyard-order history is read.
- **Eligible decision.** Folding applies to `PlayLand`, `CastSpell`,
  `ActivateCardAbility`, `Foretell`, `ActivateAbility`, `TapForMana`,
  `WaterbendTap`, permanent and graveyard `ChooseTarget`, `LearnDiscard`,
  `LearnTakeLesson`, cost-component selections, `DeclareBlocker` over
  interchangeable attackers, and `SelectCard` over Battlefield, Hand,
  Graveyard, face-up Exile or outside-game Sideboard. `TurnFaceUp` never folds
  (its object is face down), nor do positional and order-sensitive choices:
  Library cards, Stack objects as fold members, `ChooseMode`, `ScryCard`,
  `OrderLibrary`, `OrderGraveyard`, `ChooseTrigger`, `DistributeCounters`, `PassPriority`,
  `PayCost` and `Decline`. Multi-pick permutation orders (picking A then C
  versus C then A) and assigning two interchangeable blockers across two
  different attackers in either order remain separate.

Surviving actions keep their relative order, `ActionSpace`'s shape and policy
input layouts are unchanged, and a space folded to one action is skipped under
`skip_trivial` like any forced choice (and counts as no choice for loop
detection). `Offer.aliases` and experience `InteractionOffer.aliases`
(`list[SubjectRef]`, omitted when empty) list live in-zone folded copies only so
Academy can keep every copy on the board or in hand interactive while sending
the one canonical Command; outside-game sideboard `LearnTakeLesson` copies stay
in `Game::action_aliases` for lowering, and compound offers lower folded members
through `Game::action_aliases`. A Command naming an offer id removed by folding
is rejected as unknown; recordings written before this change replay by action
index only at their own engine revision.

### Automatic source preference

Pay `{1}{G}` with an empty mana pool and two untapped Mountains and a Forest:
automatic payment taps one Mountain and the Forest. With equal follow-up
scores, it uses a basic Forest before a green mana creature to pay `{G}`.

Automatic payment removes unnecessary fixed-source taps and uses a bounded
mana-cost heuristic to prefer the remaining sources (`flow/mana/autotapper.rs`).
It prefers, in order: more affordable follow-up costs, more hand costs, then
more instant-timing hand costs. It considers at most 64 distinct hand-cost and
ability records. Targets and other costs are only partially checked, and
different follow-ups may need incompatible spending remainders: the score is
not a count of playable cards or a global optimum. Single-use abilities with
the paid cost are excluded, including another source's equal-cost ability.

Ties among fixed sources favor basic lands, other lands, utility lands, other
permanents, then creatures. Within each tier, colorless output comes first.
The engine and heuristic count a lone plain `{T}: Add` mana ability as one
fixed source, whether printed or granted. Its output must be fixed and
unrestricted, with no other costs or effects. Manual payment offers one
`TapForMana` action. An activation tax keeps the tap on the priced activation
path. A second mana option or any other battlefield activation puts a
noncreature land in the utility tier. For example, a land enchanted with
Imprisoned in the Moon pays `{1}` before Secret Tunnel.

The class search stops after 1024 arithmetic checks and keeps a payable
candidate. Payments with saved obligations only receive surplus pruning.
If fixed sources cannot pay, the planner can choose the output of a simple
tap activation such as Kyoshi Village and use the same tiers to prune
surplus taps.
The preview shows that source and its output. In manual payment mode, sacrifices, life payments and abilities with other
effects remain explicit payment choices. Native spending choices determine
the exact mana receipt. Source preference has no setting.

### Manual mana sources

Under the default `mana_payment="manual"` (with `mana_floats="off"`), a cast,
activation or resolution payment opens a prompt only when the player can finish
it in two distinguishable states. Simple tap-for-mana abilities — dual lands
such as Kyoshi Village, any-color sources such as Birds of Paradise or Arcane
Signet, Great Divide Guide grants, and restricted simple taps such as Jasmine
Dragon Tea Shop or Hermitic Herbalist — follow the same rule as fixed-output
lands.

With Kyoshi Village and one Plains untapped, casting a `{1}{W}` spell finishes
at once with no payment prompt. With four identical untapped Mountains for
`{2}{R}`, or Kyoshi Village and two identical Plains for `{1}{G}`, the game
likewise pays without prompting — tapping Kyoshi Village and one Plains,
leaving the other Plains untapped.

With Kyoshi Village and three identical untapped Plains for `{1}{W}`, choosing
between the dual land and a Plains is a real difference, so the payment stops
and offers one action per class of
[indistinguishable](#indistinguishable-objects) useful sources beside `PayCost`:

```text
0  ActivateAbility  Tap Kyoshi Village for {G}/{W}
1  TapForMana       Tap Plains for {W}
2  PayCost          Pay the cost
```

Selecting action 0 taps Kyoshi Village and skips the `{G}`/`{W}` modal because
either color finishes identically (one Plains tapped, two Plains untapped).
Tapping Kyoshi Village toward `{1}{G}` with a Plains and a Forest left keeps
the color modal, because `{G}` leaves a choice between Plains and Forest while
`{W}` forces Forest.

When the pool contains black mana from a Swamp and a sacrificed Treasure,
a manual payment can offer **Spend {B} from Swamp** and **Spend {B} from
Treasure**. In an open-decklist game, these producer choices appear when a
card in the game can read where spent mana came from. Closed-decklist games
keep the choices independent of hidden cards. Spending the Swamp's mana on
Duress can leave the Treasure's mana for Devour Intellect. Equivalent copies
of a producer share an offer.

- **When a manual payment skips.** A pending mana payment completes
  automatically when no non-simple mana ability, help action (convoke,
  improvise, delve, waterbend), life-payment offer (Phyrexian pip or
  `PayLifeForMana`), life-to-mana action (Channel), hand-exile mana ability
  (such as Simian Spirit Guide) or extra float tap is available,
  automatic payment can fund the cost, no choice source floats unspent mana, spent-color
  counts cannot differ (converge spells keep the prompt when a source can
  contribute more than one color), useful modes on each source share one spend
  effect, and the useful sources produce exactly the mana needed. A payment
  with spare sources can also skip when each useful tap produces one unit,
  the number of taps is fixed, and every optional tap comes from a single
  class of game-indistinguishable, unreferenced permanents. With Sol Ring and
  two Mountains for Gray Ogre, **Pay the cost** leaves one Mountain untapped.
  Tapping both Mountains before Sol Ring leaves one colorless mana floating.
  Any distinguishing state — a land targeted on the stack,
  enchanted, animated, carrying counters, or referenced by a trigger or
  continuous effect — places that permanent in its own class and keeps the
  prompt. Plain non-creature, non-animating lands played this turn stay
  interchangeable with earlier copies when no card in the match pool reads turn
  of entry and the opposing decklist is open; creatures, non-lands,
  self-animating lands (such as Soulstone Sanctuary), and permanents with
  `power_up` abilities stay distinct when summoning sickness or turn of entry
  differs.
- **What always stops.** Non-simple mana abilities (sacrifices such as
  Treasure, hand-exile mana such as Simian Spirit Guide, life payments such as
  pain lands, mana fees such as filter lands, counted taps, once-per-turn
  limits, non-mana side effects, or triggered mana bonuses that open a color
  choice on either a choice ability or a fixed-output tap), extra taps under
  `mana_floats="usable"` or `"all"`, costs needing help taps, and
  life-for-mana payment choices (Phyrexian pips and `PayLifeForMana`) keep the
  payment open.

  For example, when paying `{R}` for Lightning Bolt, choose **Activate Simian
  Spirit Guide** to exile it and leave your Mountain untapped. With the Guide
  as your only source, `skip_trivial` takes that action for you. Automatic
  payment tries the Mountain first. Optional taxes such as Mana Tithe and
  ward still offer **Decline** before you spend the Guide.

  Life-for-mana choices stop under `mana_payment="auto"` as well:
  casting K'rrik, Son of Yawgmoth (`{4}{B/P}{B/P}{B/P}`) with four Plains,
  three Swamps and 20 life under automatic payment offers:

  ```text
  0  ChooseMode  Pay 2 life for {B/P}
  1  PayCost     Pay the cost
  ```

  Picking `PayCost` taps four Plains and three Swamps and loses 0 life; picking
  `Pay 2 life for {B/P}` once and then `PayCost` taps four Plains and two
  Swamps and loses 2 life. With only four Plains and 20 life (no black mana),
  `skip_trivial` takes the three forced life payments. The caster ends at 14
  life with four tapped Plains.
- **Actions and wording.** When a payment stops, each class of
  [indistinguishable](#indistinguishable-objects) useful permanents gets one
  offer (its other copies travel in `InteractionOffer.aliases` on Academy
  frames) and must make progress
  while leaving the announced costs and saved payments payable. Fixed-source
  taps stay `TapForMana` (policy action `TapForCost` with
  `pays_directly=False`, Command verb `tap_for_mana`); simple choice-of-color
  taps stay one `ActivateAbility` per ability rather than expanding into
  per-color actions, keeping policy input and protocol shapes unchanged.
  Native `action.description` labels simple choice taps to match fixed
  sources — `"Tap <Name> for {G}/{W}"` for 2–4 explicit modes,
  `"Tap <Name> for any color"` for all five single colors, and unit or
  restriction detail when needed (such as
  `"Tap Hermitic Herbalist for 2 mana (Lesson spells only)"`) — while
  non-simple mana abilities keep `"Activate ability: <Name>"`.
- **Color modals and resolution payments.** During an announced or resolution
  payment with `skip_trivial` enabled, `Decision::ManaChoice` skips
  automatically when every legal mode leaves the same remaining state or the
  same determined completion with no floating surplus; deliberate floats at
  priority always keep the color choice. Resolution payments (`TurnFaceUp`,
  `Ward`, and other `Decision::Payment` prompts) share the same per-source tap
  and forced/interchangeable skip rules for both basics and simple choice
  sources: when only one outcome exists, turning a creature face up pays
  immediately and ward offers only pay or decline; when there is a real source
  choice, both fixed and simple choice taps are offered alongside pay (and
  non-simple mana abilities such as Treasure remain explicit). On coupled
  boards, completing choice taps stay available alongside Pay, and both
  announced and resolution waterbend payments offer each legal fixed-source
  `TapForMana` that leaves a complete payment. For example, with Ozai, the
  Phoenix King and a flying-reading static such as Air Nomad Legacy on the
  battlefield (so mana state is payment-relevant) alongside an untapped
  Island, Plains, and Katara, Water Tribe's Hope (0 mana floating), activating
  Katara for
  `Waterbend {3}` cannot waterbend Katara first (tapping her would close the
  mana-ability window on the coupled board) and cannot pay with mana alone, so
  the `Waterbend` prompt offers both fixed taps first:

  ```text
  0  TapForMana  Tap Island for {U}
  1  TapForMana  Tap Plains for {W}
  ```

  Tapping both lands floats `{U}{W}`, after which `WaterbendTap` for Katara
  completes the payment. Under `mana_payment="auto"`, an offered
  `WaterbendTap` still runs when legal; when none is legal yet, the witness's
  fixed taps, activations and outputs run first, and optional resolution
  payments still wait for the player. Uncoupled waterbend boards keep their
  compact action space without extra fixed-land taps.

Cast, activation and resolution payments use the same feasibility check.
Each offered payment step leaves a way to finish.

With [Squandered Resources](../docs/engine.md#mana-from-a-sacrificed-land)
and one untapped Forest, you can cast Leaf-Crowned Visionary for `{G}{G}`.
Tap the Forest for `{G}`, then sacrifice it for the second `{G}`. Automatic
payment can do both. Manual payment offers only land and mana choices that
let you finish the spell.

Now try the same spell with two tapped lands, a Forest and a Reflecting
Pool, and no other mana. You must sacrifice the Pool first to get `{G}`
while it can still see the Forest. Sacrificing the Forest first would
leave the Pool unable to produce mana, so manual payment omits that choice.
With two tapped Forests, either can go first.

An activation that requires a sacrifice accounts for waterbend when offering
the ability and each sacrifice or mana alternative.
Fiend Artisan offers an X only if the player can pay the mana and still
sacrifice another creature. A creature reserved for the sacrifice can tap
for mana first, while a mana ability that sacrifices it consumes that option.
The `fixed_mana_tap_can_open_a_bonus_choice` regression gives a Mountain
`{U}{R}` production in a constructed position. Tapping it beside Heartbeat of
Spring opens the blue/red bonus choice before production finishes. The
automatic payer also completes through that choice. In an ordinary Academy
game, Mountain makes `{R}`, and Heartbeat adds `{R}` without asking.
Delve is available only when the remaining cost can be paid without
activating more mana abilities. Commuting fixed taps can still supply mana.

The check carries signed life through production, self-damage, life gain and
their replacements. Paying zero life is always legal. Positive
fees require a life total that can change and covers the fee (CR 119.4, 119.8).
A life fee on the announced cost follows mana production, so life gained along
the way can fund it. State-based loss for zero or less life is
checked after the payment completes. An empty non-terminal choice returns a
step error under either skipping setting.

While a single-cost resolution payment such as ward can still be declined, the
payer may float mana before declining. Paying still requires enough life for the
full cost when the player commits to it.

For repeatable mana costs, choose how many times to pay before selecting
sources. With Ancient Tomb and two Plains untapped at 20 life, Intrepid
Adversary offers these choices when its enters trigger resolves.

```text
0  ChooseMode  Pay {1}{W} (1 time)
1  ChooseMode  Pay {2}{W}{W} (2 times)
2  Decline
```

Choosing action 1 commits `{2}{W}{W}`. With `mana_payment="auto"`, the engine
taps Ancient Tomb (2 damage) and both Plains. Choosing action 0 costs only
`{1}{W}`, so the engine taps both Plains and leaves Ancient Tomb untapped.
With `mana_payment="manual"`, you can activate sources that keep the full cost
payable. With trivial skipping disabled, even a lone `PayCost` appears.
You can decline only at the count prompt.

The reflexive trigger adds one valor counter per payment after players have a
chance to respond. With Ancient Tomb alone, only `Decline` is available and
there is no reflexive trigger.

`OptionalManaPaymentX` works the same way. With Ancient Tomb and a Forest,
Wildborn Preserver offers X from zero through three. Paying zero still creates
the reflexive trigger.

With Wizard's Rockets and two Mountains untapped at priority, activating
Rockets offers `X = 0`, `X = 1` and `X = 2` in order. Rockets stays untapped
until you pay the chosen amount (CR 601.2b, 601.2f–h, 605.3a).

- At `X = 0`, tap and sacrifice Rockets. Its draw trigger goes on the stack
  immediately, with no color choice.
- At `X = 2`, pay `{2}`, tap and sacrifice Rockets, then choose two colors
  in WUBRG order. Picking `Choose {U} (2 remaining)` leaves blue through green
  available, so each combination appears once. Picking green adds `{U}{G}`
  together before the draw trigger goes on the stack (CR 605.3b, 603.3, 117.5).

Fixed combinations such as Cascading Cataracts still offer complete outputs.

During another spell's or ability's payment, the upfront X prompt lists only
affordable values that leave the enclosing cost payable. Casting a `{U}{G}`
spell with untapped Wizard's Rockets, Island, and Mountain under
`mana_payment="manual"` offers `X = 1` and `X = 2` (omitting `X = 0`, which
cannot pay `{U}{G}`, and `X = 3`, which is unaffordable), and filters the
subsequent color split to completions of `{U}{G}`. With two Mountains and
Wizard's Rockets under `mana_payment="auto"`, casting that `{U}{G}` spell
selects `X = 2` and `{U}{G}` automatically, taps both Mountains, sacrifices
Wizard's Rockets, finishes casting the spell, and puts the draw trigger on the
stack above it. Deliberate priority activations still leave both `X` and color
picks to the player under `mana_payment="auto"`.

Cryptex asks you to choose graveyard cards with total mana value at least 3
(`Exile <Name> to pay`). Exiling the chosen cards together puts an unlock
counter on Cryptex and lets you produce one mana of any color.

- With `mana_payment="manual"`, once you reach 3 you can choose
  `Finish exiling cards` or select more eligible cards before choosing a color.
- With `mana_payment="auto"`, the payer can activate Cryptex for a spell.
  You choose the cards. The payer finishes at 3 or more and picks the needed
  color. When you activate Cryptex at priority, you still choose the color.

Two Cryptexes can fund a two-mana spell with graveyard mana values `[3, 2, 1]`.
If you pick the 2 first, the game saves the 3 for the second activation.
With `[2, 2, 2]`, each activation needs two cards, so only one can be paid.

Thornvault Forager can tap for `{G}` or tap and forage for two mana in any
combination of colors. Choose `Sacrifice <Name> (forage)` to spend a Food,
or `Exile <Name> (forage)` to start choosing three graveyard cards. The first
exile pick commits you to that payment. All three cards leave together.

- At priority you choose from all 15 color pairs, including two of one color.
- During manual payment you see only picks and color pairs that let you
  finish paying the spell or ability.
- During automatic payment the engine can activate the Forager and choose
  the colors. You still choose what to forage with, subject to `skip_trivial`.

With two Foragers, a nontoken Food, and two cards in your graveyard,
sacrifice the Food to the first Forager. It becomes the third card the
second Forager can exile. A Food token cannot supply that third card.

These choices are on by default for every consumer. They do not expose undo,
or production at priority unless a seat
[asks for it](#mana-taps-at-priority-and-during-payment).

### Behold and other nonmana costs

When Countersculpt is cast, its caster chooses a payable additional cost
before choosing the target spell. To behold, choose a Jace you control or
reveal an eligible Jace card from your hand. The opposing viewer learns only
the printing you reveal. Theorist's Sanctum offers the same choice during
entry, with decline leaving it tapped. A land that needs two other lands to
enter untapped counts lands already on the battlefield under its entering
controller.

Warrior's Blades offers each creature its controller can afford to equip
after reading that creature's +1/+1 counters. Twinned Vision's printed
flashback route requires both the stated mana and a discard.

Choosing a counter reserves it until payment commits. H.M.S. Bounty keeps
all eight charge counters and stays a creature while Lieutenant Commander Data
chooses counters. Announcing X turns `RemoveCountersX` into a fixed
[counter-removal cost](../docs/engine.md#counter-removal-costs) on the source
(The Astonishing Ant-Man) or player (Chthonian Nightmare). At X = 0, any
other costs still apply.

`RevealChosen` (A Killer Among Us) requires the activating player to be the
player who secretly chose for that permanent. Paying it reveals the choice onto
the permanent right before any co-occurring sacrifice commits so last known
information carries it into resolution and both seats see the revealed creature
type on the stack ([secret permanent choices](../docs/engine.md#secret-permanent-choices)).

### Mana taps at priority and during payment

The seat chooses when to offer ordinary mana abilities at priority, including sources
with a choice of colors. With `off`, Kyoshi Village can pay for a green or
white spell during payment and can activate its draw ability at priority.
Two independent settings follow each seat. `mana_payment="manual"` offers useful source taps and automatic completion. With `"auto"`, the engine chooses how to fund each accepted cost, including sources, their colors and the units to spend. Optional costs still offer pay or decline. A deliberately floated source retains its output choice. Both payment modes support all three float levels.

```python
import managym

setup = managym.GameSetup([first, second], mana_floats=("all", "off"), mana_payment=("auto", "manual"))
```

Use `mana_floats=("usable", "off")` to offer priority floats when a listed action can
spend mana, the activation has additional costs or effects, or tapping that
source can trigger an ability.
The engine inspects the listed actions without checking individual mana colors.
Manual payment with usable or all floats also offers extra payment-time taps.

With two identical untapped Forests and a creature spell in hand, the first
seat's priority space is what it was, followed by one tap per class of
[indistinguishable](#indistinguishable-objects) sources:

```text
0  CastSpell     Badgermole Cub
1  PassPriority
2  TapForMana    Forest
```

Taking action 2 taps that Forest and adds `{G}` to the seat's pool. The seat
keeps priority and is offered the remaining Forest; casting then spends the
floating mana first. Unspent mana empties with the pool at the end of the step
or phase, as any floating mana does. There is no undo.

[Priority-only mana abilities](../docs/engine.md#priority-only-mana-abilities)
appear after `PassPriority` even with floats off. You cannot activate them
while paying for a spell, an ability or a resolving effect.
[Hand-exile mana abilities](../docs/engine.md#hand-exile-mana-abilities) such
as Simian Spirit Guide follow `mana_floats` at priority (omitted under `"off"`,
offered under `"usable"` or `"all"`), and remain available inline during
payment windows under every float setting.

Suppose you have only Lion's Eye Diamond on the battlefield, no mana and
Think Twice in hand. Activating the Diamond discards your hand and sacrifices
the Diamond. You choose a color even with automatic payment. Choose blue
to add `{U}{U}{U}` immediately. You can now cast Think Twice from your graveyard
for its `{2}{U}` flashback cost in the same step.

Suppose you control six Forests, a Mountain, Raucous Audience and Dragonfly
Swarm. Four noncreature, nonland cards in your graveyard give the Swarm 4
power. One is Fire Nation Attacks, with flashback `{8}{R}`. Announcing it
drops the Swarm to 3 power before you can tap Audience during payment
(CR 601.2a, g). Audience now produces only `{G}`, leaving you one mana short.
With floats `"off"` the cast is unavailable. With `"all"`, tap Audience at
priority for `{G}{G}` first. You can now cast the spell in the same step.

- **The space only grows at its end.** Every action offered without the option
  keeps its index, `PassPriority` included; taps follow in battlefield order,
  one per equivalence class (eight identical untapped Forests are one action; a
  Forest that is enchanted, targeted or otherwise distinguished keeps its own
  offer). Under `action_overflow="first-legal"` the taps are the first
  actions dropped.
- **Manual payments.** During cast, activation and resolution payments,
  extra fixed-source taps follow the ordinary payment choices. A tap must
  leave reserved resources available and the committed cost payable. During a
  cast or activation payment, mana stays in the pool through production.
  The payment prompt shows what eligible floating mana can cover without
  spending it. The receipt names the units and their sources only when the
  cost is paid. Choices between colors or mana classes (such as riders or
  restrictions) remain available. For example, with Heartbeat of Spring, {U}{R} from a land
  and a bonus {U} can pay {1}{U} by spending two blue and floating red. Surplus
  stays in the pool for the priority that follows. A cost whose mana is {0}
  from the start never opens its mana step.
- **Automatic payments.** Once the player accepts a cost, the engine selects
  the sources, their outputs (including `X` and colors on inline `{X}` mana
  abilities), any waterbend contributions and the units to spend, trying
  permanent sources before exiling a hand-exile mana card on mandatory costs.
  The player still chooses X for spells, non-mana abilities and deliberate
  priority activations, as well as optional costs and spell targets.
- **Skipped decisions.** A priority window offering only a pass is skipped.
  With usable floats, a sacrifice or tap trigger can open the window even
  without a listed spend. `Env.skip_trivial_count()` includes forced passes,
  other skipped single choices and internal automatic payment actions.
- **Seat order and replay.** Both settings follow the chooser. Fixed-source
  taps and direct taps use the `TapForCost` policy action with the
  permanent as focus, told apart by `pays_directly`.
  Choice-output abilities use their activation action. Both fixed-source taps
  and mana-producing activated abilities set `Action.is_mana_ability` to
  `True`, distinguishing mana abilities from non-mana plays. Omitting both fields
  produces the same native setup, game digest and recording bytes as explicit
  manual/off for both seats. Invalid values raise `ValueError`.

### Inspecting automatic payment

Ask what automatic payment would tap for one legal action, without taking it:

```python
from managym.decision import DecisionFrame
from managym.payment import preview_payment

frame = DecisionFrame.from_json(env.semantic_decision_frame_json())
preview = preview_payment(
    env,
    viewer=frame.actor,
    revision=frame.revision,
    fingerprint=frame.fingerprint,
    action_index=pay_cost_index,  # position in the current action space
)
preview.state                       # "exact"
[s.label for s in preview.sources]  # ["Mountain", "Forest"]
preview.pool_after_spending         # the pool once {1}{G} is paid
```

Stepping that action next taps exactly those permanents in that order. The
preview is the first half of the payment itself (`Game::automatic_taps`, which
`produce_mana` calls and then taps), so it cannot propose a plan execution
does not use. The call is read-only: the state digest, RNG, revision, trace
and pending decision are the same before and after it.

When a single mana cost needs simple choice taps, the matcher assigns
floating units first, then picks taps and colors to cover the rest. The
engine still spends the resulting pool through the normal payment rules,
including restrictions and spend effects. Ordered costs and bundled mana
outputs can use the exact payment search instead.

`viewer`, `revision` and `fingerprint` bind the question to one decision. A
viewer who is not the chooser, a revision that has moved on or a fingerprint
from another offer set raises `managym.AgentError` and returns no plan.

| `state` | Meaning |
| --- | --- |
| `exact` | `sources` is the plan, in tapping order; empty when the cost is zero or the pool covers it. `pool_after_production` is always present. `pool_after_spending` is present only when every unit spend is forced. |
| `needs_choice` | X, an optional, alternative or additional cost, an open target, or a triggered bonus mana choice on the hovered tap can still change the cost or output, or mana alone cannot pay a cost that life, taps or exiled cards may help pay. `explanation` names the choice; there are no sources. |
| `unavailable` | The preview has no plan using only taps and pooled mana. Auto can still pay with other mana abilities, such as sacrificing a land to Squandered Resources. |
| `not_applicable` | The action has no automatic payment to preview. This includes choosing which floating mana to spend, paying 2 life for a pip, and activating a mana ability (whether it has a color choice or its own fee). |

The preview reads the cost as the payment owes it (`Payment.owed`). While a
sacrifice, discard, exile, forage or counter removal is still the payer's to
choose, the state is `needs_choice`. Once those are paid, the preview can
show an exact plan if taps and pooled mana suffice. What is committed to the
cost is a fact of the pending decision, `decision_context.paid`, one phrase per
contribution in the order committed ("Gray Ogre will tap when you finish") with
the current object. Same-name reserved creatures include the board number from
that object reference. It is there at every payment step, including one with no
Pay offer. A chosen sacrifice or return-to-hand permanent leaves as the payment
completes, so until then its phrase is "Gray Ogre, sacrificed when the payment
completes" or "Gray Ogre, returned to its owner's hand when the payment
completes". A reserved counter removal names its counter kind the same way:
"H.M.S. Bounty, Unlikely Timeship, charge counter removed when the payment
completes" while pending, and "removed a charge counter from H.M.S. Bounty,
Unlikely Timeship" once committed. A card reserved for delve stays in the
graveyard until payment completes, rendering as "Opt, chosen for exile to delve"
while pending and "exiled Opt to delve" on the stack. The receipt keeps the
graveyard appearance. Text follows its immediate successor in exile
(CR 400.7j). When a permanent contributes more than one
entry, Academy's board card joins its phrases with `"; "` while the rail lists
each entry in order. A waterbend paid as an effect resolves lists its taps the
same way. A cost with Phyrexian pips, `PayLifeForMana` substitution, convoke, improvise
or delve previews its mana route like any other: automatic payment pays mana
with mana and never spends life or picks a creature, artifact or card. When
mana alone cannot pay, the state is `needs_choice` until the payer's own life
payments, taps or exiles leave a remainder mana covers.

A cast offer, or the target that completes it, previews the spell's cost; a
non-mana activated ability previews its fee; `PayCost` previews the pending
payment. A fixed source-tap offer previews tapping that source and then paying
automatically, with the chosen source first; if tapping that source triggers a
bonus mana choice or leaves a waterbend cost that mana alone cannot cover, the
preview reports `needs_choice`. Each source carries its
object reference, name and output. Pools carry the six amounts and the restriction, spend-effect and
combat-expiry classes of the mana in them.

This is an inspection API for Academy and tools. It adds no action,
observation field or encoder column, and nothing in `Env.step`, `VectorEnv`,
search or training calls it.

When choosing targets, a spell uses the colors and card types of the face being
cast. An ability uses its source’s current characteristics, or its last known
characteristics if the source has left. A cast trigger can have both `from_ability`
and `source_is_spell` set. The first describes the targeting ability, the
second its source (live spell or `spell_lki`). Protection from colored spells
checks the source. The engine checks each target again
on resolution. Knight of Grace therefore permits its controller’s black
spells and excludes an opponent’s black spells and abilities from black
sources. Shroud bars both players from targeting a permanent. Python exposes
it as `Keywords.shroud` and the policy reads it in the effective characteristics program.
Choices, batches and entry copies share the [object clause](../docs/engine.md#object-clauses)
used by targets and can select a shrouded permanent. Academy and the text
observation show effective protection and qualified hexproof on permanents
and hexproof on players.

### Interactive decisions (single and grouped)

Crew and saddle let the player keep choosing eligible creatures after reaching
the required total power. Choose **Finish crewing** or **Finish saddling** to
tap the selected creatures together and put the ability on the stack. When no
further selection is legal, the cost completes automatically.

When a spell produces a copy for each eligible target, the player who controls
the copies chooses which target's copy resolves next. Academy and the text
view show each committed recipient in resolution order, using the same object
references as the offers. The copies go onto the stack together after the
order is complete.

Multi-part decisions such as combat declarations and library arrangements still
execute as sequential native `Action`s (`Game::step`, `Env.step(action: int)`),
keeping RL/search action spaces, observations and replay digests unchanged.
Above `Env.step`, `Env` exposes one unified interactive decision surface
(`managym/src/flow/decision_group/`, typed models in `managym.decision_group`):

```python
from managym.decision_group import DeclareAttackersChoice, ScryChoice

decision = env.decision()  # defaults to current actor; None if terminal
if decision is not None:
    if decision.kind == "declare_attackers":
        choice = DeclareAttackersChoice(
            attackers=[c.item for c in decision.declarable[:2]]
        )
        preview = env.preview(choice, at=decision.address)
        # preview.complete is True, preview.refused is None
        # preview.outcome.attackers lists the declared attackers
        # [(s.action_index, s.revision) for s in preview.steps] are the sequential steps
        obs, reward, done, trunc, info = env.submit(choice, at=decision.address)
    elif decision.kind == "scry":
        choice = ScryChoice(
            top=[decision.items[0].item],
            bottom=[c.item for c in decision.items[1:]],  # top-most of bottom group first
        )
        obs, reward, done, trunc, info = env.submit(choice)
    else:
        # SingleDecision (or any single raw step via decision.offers):
        obs, reward, done, trunc, info = env.submit(decision.offers[0].id)
```

Supported `Decision` kinds and grouped activation thresholds:

| `kind` | Active when | Descriptor fields (besides `address`, `offers`) | `Choice` model and fields | `Outcome` fields |
| --- | --- | --- | --- | --- |
| `single` | any other decision, or below threshold | — | `int` (raw offer id) | `offer_id` |
| `declare_attackers` | `>= 1` declarable creature | `declarable` (`AttackerItem`: `item`, `label`, `can_attack`, `must_attack`), `committed` (`PlannedAttack`) | `DeclareAttackersChoice(attackers)` (`PlannedAttack`: `entity`, `incarnation`, optional `defender`) | `attackers` (`PlannedAttack`) |
| `declare_blockers` | `>= 1` declarable creature | `declarable` (`BlockerItem`: `item`, `label`, `can_block`, `must_block`), `committed` (`PlannedBlock`) | `DeclareBlockersChoice(blocks)` (`PlannedBlock`) | `blocks` |
| `scry` | `>= 2` remaining cards | `items` (`DecisionCard`), `committed_top` (`DecisionCard`), `committed_bottom` (`DecisionCard`) | `ScryChoice(top, bottom)` | `top`, `bottom` |
| `surveil` | `>= 2` remaining cards | `items` (`DecisionCard`), `committed_graveyard` (`DecisionCard`) | `SurveilChoice(graveyard)` | `graveyard`, `kept` |
| `order_library` | `>= 2` remaining cards | `end` (`"top"` or `"bottom"`), `items` (`DecisionCard`), `committed` (`DecisionCard`) | `OrderLibraryChoice(order)` | `end`, `order` |
| `partition_piles` | `>= 2` remaining cards | `items` (`DecisionCard`), `committed_face_up` (`DecisionCard`), `committed_face_down` (`DecisionCard`), `public` (when both piles are revealed) | `PartitionPilesChoice(face_up)` | `face_up`, `face_down` |

- **`env.decision(viewer=None)`** returns the active `Decision` for `viewer`
  (defaulting to the current acting player), or `None` when the game is over or
  `viewer` is not the chooser. Every `Decision` carries its optimistic-concurrency
  `address` (`DecisionAddress(viewer, revision, fingerprint)`) and the raw
  single-step legal `offers` (`list[Offer]`), where each `Offer` carries a
  human-readable `label` (such as `"Play Mountain"`, `"Cast Gray Ogre"`,
  `"Pass priority"`), its viewer-safe `source: SubjectRef | None`, and any
  viewer-visible live in-zone folded copies in `aliases: list[SubjectRef]`
  (omitted when empty; outside-game sideboard `LearnTakeLesson` copies stay in
  `Game::action_aliases` for lowering) without changing
  `semantic_decision_frame()` fingerprints. Halfway through raw
  stepping a grouped decision, `env.decision()` returns the remaining undecided
  items plus immutable `committed*` state (and drops to `SingleDecision` below
  threshold).
- **`env.preview(choice, *, at=None)`** is read-only: the live game's state
  digest, RNG, revision, trace and pending decision do not change. `choice` is
  either a single `int` offer id or a grouped `Choice`; `at` defaults to the
  current decision's address and accepts an explicit `DecisionAddress` for
  optimistic concurrency (raising `managym.AgentError` on stale/non-actor
  address or mismatched choice kind). For attackers, each `AttackerItem.can_attack`
  lists permanent defenders (planeswalkers); supply a
  `PlannedAttack(entity=..., incarnation=..., defender=...)` to attack one, or
  omit `defender` to attack the defending player. When
  [indistinguishable](#indistinguishable-objects) creatures are declared, after
  one declines to attack or block later identical copies are not offered that
  choice; `env.preview` normalizes a combat choice onto the copies the engine
  asks and resolves folded attacker targets, so drafting any subset of identical
  creatures (such as the second and third of three identical tokens) succeeds
  and `outcome.attackers` / `outcome.blocks` report the canonical copies
  declared. A structurally incomplete
  choice (for example, unplaced cards in `scry` or `order_library`) returns
  `complete=False, refused=None, steps=[], outcome=None` without cloning.
  Otherwise it clones the game with its `skip_trivial` setting, compiles each
  step from the clone's own legal action space, and returns `DecisionPreview`
  with `steps`, `complete`, `outcome` and optional `refused` (`DecisionRefusal`
  carrying `item`, `label` and the engine's `reason`, such as a lone blocker on
  a creature with menace or a skipped required attack/block).
- **`env.submit(choice, *, at=None)`** commits the whole decision atomically
  (all-or-nothing): it previews first, raises `managym.AgentError` without
  mutating the live game if the choice is refused, incomplete or stale, and
  otherwise steps all compiled sequential actions, drains `observation_events`,
  and settles any built-in opponent policies so mixed-policy envs match manual
  `env.step` identically. It returns `(obs, reward, done, trunc, info)`.
- **Scry bottom order:** `ScryChoice.bottom` uses top-to-bottom reading order
  (`bottom[0]` is drawn first among bottomed cards and `bottom[-1]` sits on the
  very bottom of the library), matching `OrderLibraryChoice` with `end="bottom"`.
- Each `OrderLibrary` choice records the next card in the order. The engine
  places all the ordered cards after the final choice.
- **Purity boundary:** A grouped choice covers consecutive steps of one decision
  by one player. Between step `i` and step `i+1` (while the group is still
  active), the compiler verifies that no `CardDrawn` or `CardRevealed` event
  occurred, the RNG did not advance (catching any shuffle), and no unseen
  hidden-zone object became visible to `viewer`. If a boundary trips mid-group,
  preview stops with `complete=False, outcome=None` and `submit` refuses it.
  Effects that fire after the final step exits the group — such as drawing a
  card after Scry 2 resolves or revealing the face-up pile when `PartitionPiles`
  transitions to `ChoosePile` — complete cleanly. Surveil finishes when its
  graveyard picks commit; any following `order_library` is its own decision.

### Resolution choices

Single-branch optional "you may" instructions use `Effect::May`, and
multi-branch resolution-time pick-one choices (CR 608.2d, such as choosing a
zone to search or a free "you may X; if you don't, Y" choice) and
choice-of-output mana abilities (CR 605.3b) use
`Effect::ChooseOne`. Both suspend on `Decision::ChooseOption` (distinct from
announced CR 700.2 modes on `Program::Modes`, while keeping the wire action
`Action::ChooseMode` / `ActionSpaceKind::Modal`), emitting stage
`"optional_effect"` for binary take-or-decline choices and `"resolution_mode"`
for multi-branch choices. `--test catalog` rejects a printed `{0}` cost for
`Effect::OptionalPayment`. A dynamic cost that resolves to `{0}` still offers
both payment and decline.

Proliferate offers each permanent and player with counters and a finish action.
Finishing puts one counter of each existing kind on every chosen recipient as
one batch. Repeated proliferations open separate choices. When an Aura would
enter without an attachment, its controller chooses a legal permanent already
on the battlefield. With no legal attachment, an Aura stays in its original
zone or goes to its owner’s graveyard from the stack.

Owned outside-game copies appear as candidates for Learn and Extrapolate the
Impossible. Extrapolate keeps the selection private until two differently
named copies are chosen, then shows both to the opponent for their choice.
Arc of Fortune collects both players' answers in active-player order before
any discards or draws. Ancestral Recall and Ancestral Craving each offer both
players as targets. The chosen player draws three cards when the spell resolves.

### Combat declaration and damage rules

Each offered block or decline can still complete a legal declaration satisfying
the greatest possible number of requirements (CR 509.1b–c). Blocking a creature
with menace commits at least two blockers.

A creature that can't attack alone needs a legal partner (CR 508.1c–d).
If Pet Sehlat must attack and Storm, Windrider
stops Wind Drake, a lone Gray Ogre gets `must_attack=True`. With two identical
Ogres, a grouped plan can name either one. Sequential offers rule out both
copies on a decline, so the first Ogre must attack.

Toby’s 4/4 Beast can’t block alone (`Restriction::CantBlockAlone`). Another
creature must block on the same side, even if it blocks a different attacker
(CR 506.5, 509.1b–c). With three identical Beasts facing one ordinary attacker,
the distinct declarations use 0, 2, or 3 blockers. A grouped plan naming just
one returns a `DecisionRefusal` without changing state.

If the Beast must block and has only one legal partner, that partner gets
`must_block=True`. With two interchangeable partners, a grouped plan can name
either one, while sequential offers require the first. Removing the partner
after declaration leaves the Beast blocking.

When a creature must attack a specific player (such as Ursine Monstrosity's
`AttackRequirement` or Maximum Carnage's `EachCreatureAttacksAndAvoidsController`),
its `AttackerItem` reports `must_attack=True` and restricts `can_attack` to
permitted required defenders — omitting planeswalkers when required to attack
the defending player. Omitting the creature or naming a non-required defender
is refused by `env.preview` / `env.submit` and returns `AgentError` on direct
declaration. If `CantAttackYou` or an `AttackTax` applies to that player, the
specific-player requirement does not bind and never forces paying a cost
([attack requirements](../docs/engine.md#attack-requirements)).

During attacker selection both viewers can see the attackers chosen so far.
Raid becomes true for the attacking player when a nonempty
declaration finishes and lasts through the turn, even if those creatures leave.
Linden triggers for each white attacker her controller declares. With two white attackers
and an ability that doubles her triggers, each attacker accounts for two
occurrences. A creature that enters attacking can deal combat damage. Its
first declaration in a later combat still counts as its first attack for
Aurelia. Leaving and returning starts a new attack history for that creature.
Extra combats preserve raid and each creature’s history until the turn ends.
Yuriko, Blade of the Mighty gives double strike to a creature that is the sole
attacker at a player. An attacker at that player's planeswalker has a separate
destination.

Jiang Yanggu, Alone triggers when exactly one creature attacks a particular
player, even if another creature attacks that player's planeswalker (CR 506.6).

At the combat damage step, the attacking player assigns damage among the
remaining blockers. Each choice names the attacker, the current blocker and
the amount. A trampler can assign damage to the defending player once every
blocker has been assigned lethal damage. For example, a 5-power trampler
blocked by an undamaged 2/2 can assign 2, 3, 4 or 5 to it. The defender takes
the rest. Without trample, that sole blocker takes all 5. The engine deals
the assignments together after the final choice.

In the policy input, the attacker holds the amount still to
assign. Each offer gives the amount for the current blocker. An edge joins each earlier assignment to
its source and recipient, including a choice of zero. With trample, the last
split points to the player or planeswalker who will take the remainder.
Damage marked on permanents changes when the engine deals the assignments.

When a combatant has first strike or double strike (CR 510.4), the first damage
step is exposed as `StepKind::FirstStrikeCombatDamage` (`COMBAT_FIRST_STRIKE_DAMAGE`,
discriminant `7`), followed by the regular `StepKind::CombatDamage`
(`COMBAT_DAMAGE`, `8`) through `StepKind::Cleanup` (`ENDING_CLEANUP`, `12`).
`Observation.toJSON()` writes `turn.phase` and `turn.step` as their public enum
names while `Observation.from_json` continues to decode 0.2.x integer codes
([turn steps and Observation JSON](../docs/engine.md#turn-steps-and-observation-json)).
Each permanent's `first_strike_participant` remembers whether it had first strike or
double strike when the first step began, including after its abilities change.

When no creature attacked or entered attacking, the policy input's `step_after_passes`
reports `EndOfCombat` during `DeclareAttackers` priority on an empty stack.
The public fact log omits `BlockersDeclared` and passes in the skipped blockers
and damage steps. [Empty combat steps (CR 508.8)](../docs/engine.md#empty-combat-steps)

After declaration, effects can make a creature block, put a creature onto the
battlefield blocking, or make an attacker blocked without a blocker. Each
route sets the combat state used by damage, observations and block triggers.
[Block triggers and effect-added blockers (CR 509.3)](../docs/engine.md#block-triggers-and-effect-added-blockers)

[Unblocked attack triggers](../docs/engine.md#unblocked-attack-triggers)
check once when blocker declaration ends, before priority in
`COMBAT_DECLARE_BLOCKERS`, even when no blockers were declared.

Unconditional static "can't block" rules (`StaticAbility::restriction(..., Restriction::CantBlock)`)
and duration-limited `Modification::Restriction(Restriction::CantBlock)` effects
exclude the creature from eligible blockers and report
`PermanentRestriction::CantBlock` once per source in permanent details;
filtered `BlockRestriction` rules (`CantBlock` and `CantBeBlockedBy`, in
`StaticAbility::BlockRestriction(StaticBlockRestriction)` for self-only or
scoped statics, or `Modification::BlockRestriction`) require
a nonempty predicate and share one attacker–blocker pair check.
[Blocking restrictions (CR 509.1b)](../docs/engine.md#blocking-restrictions)

### Reading creature types and counted bonuses

Taurean Mauler has every creature type in every zone. Master Piandao can
reveal it as an Ally from the library. On the battlefield Dwynen counts it
as an Elf, and Crossway Troublemakers grants it deathtouch and lifelink
while it attacks. A type-setting effect can replace its creature types in
layer 4. Removing its abilities in layer 6 leaves those types in place.

Counted bonuses read the source's controller. Blanchwood Armor counts that
player's Forests even when another player controls the enchanted creature.
Tempest Djinn counts each basic Island its current controller controls.
Lost Order of Jarkeld is 1/1 in hand, on the stack, and in the graveyard.
As it enters, its controller chooses an opponent. On the battlefield its
power and toughness track that player's creature count plus one, even if
someone else gains control of Lost Order.

### Types and abilities during entry

When Arbiter of the Ideal untaps, reveal the top card of its controller's
library. If it is an artifact, creature, or land, that player may put it onto
the battlefield with a manifestation counter. It is already an enchantment
when entry triggers see it. The added type lasts for that battlefield
appearance, including if the counter is removed.

Each Voice of All chooses a color as it enters, including a token copy.
Doubling Season increases the token count before either entrant asks for its
color. Both choices are made before the two tokens enter.

Rune of Flight gives an enchanted creature flying. When it enchants
Colossus Hammer, the Rune grants the Hammer an ability that restores flying
to the equipped creature. Moving the Hammer keeps its removal before the
Rune's grant. If Emerald Charm then removes flying, the creature regains it
at cleanup when the Charm expires.
[Layer 6 keyword timestamps (CR 613.7)](../docs/engine.md#layer-6-keyword-timestamps)

### Reading power during combat

Tapestry Warden makes your attackers and blockers use their toughness to
assign combat damage when it exceeds their power. Their power continues to
govern crew costs and noncombat effects.

Courageous Goblin and Ruby, Daring Tracker check for a creature with power
four or greater as attackers are declared. Once either ability triggers, removing that
creature leaves the bonus intact. Nessian Hornbeetle and Surrak, the Hunt
Caller also check their conditions as their beginning-of-combat abilities
resolve. Hornbeetle needs another creature with power four or greater.
Surrak needs total power eight or greater, counting negative power as well.

When Ashroot Animist or Halana and Alena, Partners has a trigger on the
stack, both viewers can inspect the source power in the stack label. The
amount follows changes to the source until resolution or departure. If the
source leaves, the trigger retains its last battlefield power even if the
card returns. Bulk Up similarly reads the target's power at resolution. A
creature at −2 power goes to −4, and flashback uses the same calculation.
Bite Down uses the power of the creature dealing damage at resolution.
If either target leaves and returns first, it deals no damage.

### Ordering graveyard replacements

With two Dryad Militants on the battlefield, discarding Lightning Bolt to pay
for Seize the Spoils pauses before the card leaves the hand. Choose which
Militant applies. The Bolt goes to exile and the same payment continues.
A spell whose targets have all become illegal stays on the stack until its
controller chooses the replacement. For a card in hand or library, its owner
makes that choice.

Progenitus and Darksteel Colossus reveal and shuffle into their owner's
library when they would go to a graveyard. A milled Colossus stays in its
library, and both viewers lose their knowledge of its position when the
library is shuffled. Its old object reference expires. On the battlefield,
losing all abilities removes the replacement.

When Gravebane Zombie and Darksteel Colossus would die together, the
Colossus is shuffled into the library and the Zombie remains on top.
Both players can follow the Zombie's position after the shuffle.

When Myojin of Night's Reach makes an opponent discard their hand, all its
cards remain in hand until the replacement choices are complete. Wilt-Leaf
Liege enters from that hand and still counts as discarded. Discarding the
Liege to pay for your own spell puts it in the graveyard.

When an instruction or cleanup requires multiple discards, each selection
remains in hand until the set is complete and the engine resolves its
replacement choices. Tinybones, Pocket Nuisance triggers once for that
player's entire discard. Titanbones, Towering Heart can trigger when exile
replaces its discard destination. Jiang Yanggu counts every committed
discard by its controller that turn, including payments and replaced moves.

`Effect::Discard` selects its discarding player(s) with `who: PlayerSelector`
(defaulting to `You`) and prompts a single player with cards in hand directly;
discarding already-selected cards (from `SelectCards` or `EachPlayerChooses`)
uses `Effect::DiscardCards { what }`, keeping only objects currently in a hand
(CR 701.9a). Whole-hand discards use `Effect::DiscardHand { who }`, which moves
every selected player's hand together in one event.
When both players discard, as in Chapter II of The Death of Gwen Stacy,
they choose privately in active-player order. A player with at most the
requested count chooses their entire hand automatically. All three verbs bind
their committed discards to `CardsThisWay` (not `Moved`), and catalog checks
reject hand-to-graveyard `Effect::Move` in authored cards.

Banner of Kinship asks for a creature type before it enters. Choose the
alphabetical group, then the type. Both players can inspect the chosen type
after entry. A changeling counts toward the fellowship counters and receives
the bonus. Giada and Prime Speaker Zegana likewise count creatures already on
the battlefield before a simultaneous entry.

### Searching for matching names

Splinter searches the artifact's controller's graveyard, hand, and library
using the artifact's name as it last existed. Every match in the graveyard
must be exiled before the player can finish. The player may leave any number
of matches in the hand or library. Lobotomy with an empty revealed hand
still lets the caster inspect the searched zones and then shuffles the
library.

### Revealing a hand and paying by revealing a card

Telepathy lets its controller see the opponent's hand. Those cards stay in
hand and hidden-world sampling keeps their exact printings while they are
visible. The viewer keeps the deck composition facts they learned when the
hand becomes hidden again. Silvergill Adept can reveal another Merfolk from
its controller's hand even while Telepathy already shows it. Each explicit
reveal emits a reveal event. The mana branch adds its cost before casting
cost reductions.

### Shuffling chosen graveyard cards

Loaming Shaman's trigger first targets a player, then offers cards from that
player's graveyard. The player shuffles their library after the chosen cards
move, including when the controller chooses zero cards.

### Reading turn and combat damage history

Cruel Calculations draws cards equal to the number of cards that went from
the target player's library to their graveyard this turn. A card sent to
exile by a replacement does not count. Scry and surveil count when the
instruction completes, even if the library is empty or every looked-at card
stays on top. That history lets Surveillance
Phantasm attack despite defender, lets Proctor of Potential return from the
graveyard, and changes Desperate Futurescribe's combat bonus to a counter if
it holds when the ability resolves.

Darklight Phoenix counts creature deaths under either player's control.
Grim Repriser looks for positive noncombat damage to an opponent this turn.
Command the Stage checks the immediately preceding turn at each upkeep.
Ruric Thar, Magecrusher loses hexproof after dealing combat damage. That
history survives turn changes and starts fresh if Ruric Thar leaves the
battlefield and returns.

### Controlling another player's turn

Emrakul's cast trigger lets you make the opponent's decisions on their next
turn, using their resources. If they skip that turn, control waits. Each
resolved trigger gives them an extra turn afterward, even if another effect
takes over their decisions. See [Player control](../docs/engine.md#player-control)
for turn order and visibility.

### Additional upkeep steps after combat

When Obeka, Splitter of Seconds deals 2 combat damage to a player, you get
two upkeeps after combat. You skip untap and draw in both. Phyrexian Arena
triggers twice, while Mishra's Bauble and Paradox Haze do not repeat.
See [Additional steps and upkeep-only phases](../docs/engine.md#additional-steps-and-upkeep-only-phases)
for how extra combats affect the order.

## Licence

`managym` is licensed under the [MIT licence](../LICENSE) for project-authored
software.

Manabot is unofficial Fan Content permitted under the Wizards of the Coast
[Fan Content Policy](https://company.wizards.com/en/legal/fancontentpolicy).
Not approved or endorsed by Wizards. Portions of the materials used are
property of Wizards of the Coast. ©Wizards of the Coast LLC.
