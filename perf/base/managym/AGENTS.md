# Managym engine agent guide

## Rust commands and bindings

- Serialize Cargo/Maturin builds across checkouts via `/usr/bin/lockf -k /tmp/manabot-native-build.lock`, releasing between commands (`CARGO_BUILD_JOBS=2`, `1` on 16 GiB hosts; `--test-threads 2`). Pre-build tests with `cargo test --no-run` (no timeout); on macOS (no `timeout`), bound only test execution after `lockf` via `perl -e 'alarm 285; exec @ARGV' -- <cmd>`.
- Rebuild `managym/_managym*.so` atomically via `uv run python scripts/build_managym_extension.py`; check Python bindings without linking via `cargo check -p managym --features python`.
- Validate Rust in debug (`cargo nextest run --profile ci --ignore-default-filter`); `-j` sets test threads, not build jobs.
- Before pushing Rust edits, run `cargo fmt --all -- --check` (and `cargo clippy --workspace --all-targets`, no `-D warnings`, after cross-crate edits or syncing `main`).
- Match package selection in local release benchmarks: workspace defaults enable `fixtures`, `-p managym` uses package defaults.

## Decisions, replay, and observations

- Return broken runtime invariants as `Result<_, AgentError>`, never `expect`/`panic!`.
- `active_player` is turn owner; `Decision`/`Action.player()` is rules owner; `ActionSpace.player` (`publish_action_space`) is chooser — read it directly, never remap.
- Give fixtures distinguishable choices (trivial skipping folds single offers); use `combat_priority_setup` for combat priority.
- Inside `ForPlayer`, resolving spells/abilities keep their controller across nested choices; discard replacements check it, incl. resolution-paid discards.
- Prefer `decision`/`decision_group` over `offer` in core code; test declaration-offer changes with a recorded object-bound `Command` across cold snapshot restore.
- Snapshot/object changes must pass a real `main` replay: migrate on read only if `state_digest` holds, else fail closed.
- Canonical viewer JSON strips `action_space.focus`; never feed `toJSON`/`from_json` round-trips to native heuristics — replay decisions instead.
- Search clones drop stats/sinks and copy provenance (rollback restores them): `fork_unobserved` for rollouts, `fork_observed` for previews, `Game::clone` only to keep pending events/history.
- Install retained vector roots via `reset_each_into_buffers(setups, seeds=seeds)`; reset-then-reseed logs a spurious interrupted game.
- Focus: resolution payments (ward/"unless pays") and off-battlefield activations focus `object_id`; battlefield activations focus `permanent.id`.
- Policy input readers bind either card-frame layout from checkpoint metadata and fingerprint their contract; other layouts need their writing revision.
- Native priority orders casts before pass; a sampled pass proves the retained prefix keeps all casts.
- Open-ended vocabularies (counters, subtypes, sets, used abilities, continuous/copy effects) use fact rows, never fixed columns.
- Stacked activations own chosen effects; encode effective abilities via `cards::tokens::public_activation`.
- Model rules/observations after the CR; project new public state to `Observation`, `Experience`, `PolicyInput`, `text_observation`, and Academy in the same PR (append enum discriminants or omit-empty fields).
- Suspended `Decision` frames are acting-seat-only and bind a live parent's `source`; test waiting-seat visibility on public surfaces (stack, `PolicyInput`, `DecisionContext`, `recent_events`).
- Record reveals at their rules site and update the viewer ledger before moves/shuffles erase evidence; deal unseen zones jointly under slot constraints and keep unexposed move sources.
- Face-down exile can emit `CardMoved` before look-at resolves — public board capture must honor `face_down`; only `FaceDownExile` grants look-at permission, never play grants.
- Encode known `CardDefId` facts as `TokenKind::DefinitionRef`; public declarations read saved `CardDefId`s in `KnownDecklist::admit` and policy input. Test both viewers across zone moves.
- `PlayerConfig::new` bypasses submitted-deck admission; admission-rejection fixtures must call `.submit_to_world()`.

## State, identity, and performance

- Box cold fields (`Option<Box<...>>`) for `size_of` ceilings and large `thread_local!` caches (`dlopen` TLS); keep hot tables like `ZoneManager.slots` inline.
- Hold `ObjectId` for targets/events and `CardId` for ownership/"that card"; facts cross zone changes only via a `CarryOver` field citing CR 400.7, never hand-copied.
- Use dense `CardDefId`s in hot loops; key external hashes, fixtures, receipts, and replay/model boundaries by stable card key + definitions.
- Route `flow/` moves through `LatestAppearance` (`move_appearance`/`move_object_with_entry`), cessation through `cease_object` (LKI), and quiet transitions (meld) through `capture_object_move`.
- Departed-source consumers read LKI and `source_base`/`source_face`, never a later appearance's copy state; recorded predicates use `recorded_object_matches_predicate`.
- Bind a triggering object's controller in trigger `context` and read `TriggeringController` at resolution (live/LKI, CR 608.2h); reserve `TriggeringPlayer` for event-fixed players.
- Mutate `TrackedState` via focused methods with immutable fast paths (`DerefMut` calls `invalidate_all` even on `None`).
- Combat declaration queues/declined lists are not `TrackedState` writes and must never feed layers, statics, or triggers.
- Definition-derived statics apply in definition order; granted statics keep acquisition order when attachments renew timestamps ([Layer 6](../docs/engine.md#layer-6-keyword-timestamps)).
- Card-definition AST types in `state/src` implement `Walk` (`managym_state::walk`); walk via `Visitor`, never `serde_json::to_value`.
- Duration-bounded changes ("until end of turn", etc.) are `Effect::ApplyContinuous` (`state/effect.rs`), never `Permanent`/`Player` fields.
