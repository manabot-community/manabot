# Managym engine agent guide

## Rust commands and bindings

- Serialize Cargo/Maturin builds across checkouts on one foreground blocking lock (macOS: `/usr/bin/lockf -k /tmp/manabot-native-build.lock`), releasing between commands (`CARGO_BUILD_JOBS=2`, `1` on 16 GiB hosts; `--test-threads 2`).
- Rebuild `managym/_managym*.so` atomically via `uv run python scripts/build_managym_extension.py` (avoids macOS codesign `SIGKILL`).
- Check Python bindings without linking via `cargo check -p managym --features python` (maturin supplies macOS Python linker flags).
- Validate Rust in debug (`cargo nextest run --profile ci --ignore-default-filter`); `-j` is test threads, not build jobs.
- Match Cargo package selection in local release benchmarks: workspace defaults enable `fixtures`, whereas `-p managym` uses package defaults.

## Decisions, replay, and observations

- Return broken runtime invariants as `Result<_, AgentError>` (optional `debug_assert!`), never `expect`/`panic!`.
- `active_player` is turn owner; `Decision`/`Action.player()` is rules owner; `ActionSpace.player` (resolved once in `publish_action_space`) is chooser — read it directly, never remap.
- Give fixtures distinguishable choices (trivial skipping folds single offers); use `combat_priority_setup` for combat priority.
- Inside `ForPlayer`, the resolving spell/ability keeps its controller across nested choices; discard replacements check that controller, incl. resolution-paid discards.
- Prefer `decision`/`decision_group` over `offer` in core engine code; when changing declaration offers, test a recorded object-bound `Command` across cold snapshot restore.
- When changing snapshot setup or object representation, test a real `main` replay with actions: migrate at read time only if `state_digest` still holds (no second live path, no weakened digests); otherwise fail closed and document the boundary.
- Canonical viewer JSON strips `action_space.focus`; never feed `toJSON`/`from_json` round-trips to native heuristics — replay decisions instead.
- Search clones drop stats/sinks and copy provenance (rollback restores them): use `fork_unobserved` for rollouts, `fork_observed` for previews, and `Game::clone` only to keep pending events/viewer history.
- Install retained vector roots via `reset_each_into_buffers(setups, seeds=seeds)`; plain reset then seed reset logs a spurious interrupted game.
- Focus convention: resolution payments (ward/"unless pays") and off-battlefield activations focus `object_id`; battlefield activations focus `permanent.id`.
- Policy input readers bind either card-frame layout from checkpoint metadata and fingerprint their shared contract; other layouts need their writing revision.
- Native priority orders spell casts before pass, so a sampled pass confirms the retained prefix still holds all cast offers.
- Open-ended vocabularies (counters, subtypes, sets, used abilities, continuous/copy effects) belong in fact rows, never fixed columns.
- Stacked activations own chosen effects (catalog joins are provenance only); project effective activated abilities via `cards::tokens::public_activation` before encoding.
- Model rules/observations directly after the CR, not derived flags; extend wire/checkpoint enums by name (or append discriminants) and project new state to `Observation`, `Experience`, `PolicyInput`, `text_observation`, Academy.
- Record reveals at their rules site and update the viewer ledger before moves/shuffles erase evidence. Deal unseen zones jointly under slot constraints; unexposed moves keep source zones.
- Face-down exile can emit `CardMoved` before look-at resolves — public board capture must honor `face_down`. Only `FaceDownExile` grants look-at permission, never play grants.
- Encode known `CardDefId` facts in policy input as `TokenKind::DefinitionRef`. Public declarations read saved `CardDefId`s in `KnownDecklist::admit` and policy input. Test both viewers across zone moves.
- Card names (`Decision::NameCard`) are not game objects; never allocate card slots or invent definitions for them.
- `PlayerConfig::new` bypasses submitted-deck admission; admission-rejection fixtures must call `.submit_to_world()`.

## State, identity, and performance

- Box cold fields (`Option<Box<...>>`) for `flow/game.rs` `size_of` ceilings, never hot tables like `ZoneManager.slots`.
- Hold `ObjectId` for targets/events and `CardId` for ownership/"that card"; facts cross zone changes only via a `CarryOver` field citing CR 400.7, never hand-copied.
- Use dense `CardDefId`s in hot loops; key external hashes, fixtures, receipts, and replay/model boundaries by stable card key + definitions; shard card metadata/rulings by set.
- Route `flow/` moves through `LatestAppearance` (`move_appearance`/`move_object_with_entry`), cessation through `cease_object` (`DepartedObject` LKI), and quiet transitions (incl. meld) through `capture_object_move`.
- Departed-source consumers read LKI and `source_base`/`source_face` provenance, never a later appearance's copy state; recorded spell/mill/discard predicates use `recorded_object_matches_predicate`.
- Combat declaration queues and declined lists are not `TrackedState` writes and must never feed a layer, static, or trigger source.
- Definition-derived statics apply in definition order; granted statics keep acquisition order when attachments renew timestamps ([Layer 6](../docs/engine.md#layer-6-keyword-timestamps)).
- Card-definition AST types in `state/src` derive/implement `Walk` (`managym_state::walk`); readers walk the typed AST via `Visitor`, never `serde_json::to_value`.
- Any duration-bounded change ("until end of turn", etc.) is an `Effect::ApplyContinuous` record (`state/effect.rs`), never a new `Permanent` or `Player` field.
