# Managym engine agent guide

## Rust commands and bindings

- Serialize Cargo/Maturin builds across checkouts on one foreground blocking lock (macOS: `/usr/bin/lockf -k /tmp/manabot-native-build.lock`), releasing between commands (`CARGO_BUILD_JOBS=2`, `1` on 16 GiB hosts; `--test-threads 2`).
- Rebuild `managym/_managym*.so` atomically via `uv run python scripts/build_managym_extension.py` (avoids macOS codesign `SIGKILL`).
- Check Python bindings without linking via `cargo check -p managym --features python` (maturin supplies macOS Python linker flags).
- Validate Rust in debug (`cargo nextest run --profile ci --ignore-default-filter`); `-j` is test threads, not build jobs.
- Run `cargo fmt --all -- --check` before publishing.
- Match Cargo package selection in local release benchmarks: workspace defaults enable `fixtures`, whereas `-p managym` uses package defaults.

## Decisions, replay, and observations

- Return broken runtime invariants as `Result<_, AgentError>`, never `expect`/`panic!`.
- `active_player` is turn owner; `Decision`/`Action.player()` is rules owner; `ActionSpace.player` (`publish_action_space`) is chooser — read it directly, never remap.
- Give fixtures distinguishable choices (trivial skipping folds single offers); use `combat_priority_setup` for combat priority.
- Inside `ForPlayer`, the resolving spell/ability keeps its controller across nested choices; discard replacements check that controller, incl. resolution-paid discards.
- Prefer `decision`/`decision_group` over `offer` in core engine code; when changing declaration offers, test a recorded object-bound `Command` across cold snapshot restore.
- Snapshot/object changes must pass a real `main` replay: migrate on read only if `state_digest` holds, else fail closed.
- Canonical viewer JSON strips `action_space.focus`; never feed `toJSON`/`from_json` round-trips to native heuristics — replay decisions instead.
- Search clones drop stats/sinks and copy provenance (rollback restores them): `fork_unobserved` for rollouts, `fork_observed` for previews, `Game::clone` only to keep pending events/viewer history.
- Install retained vector roots via `reset_each_into_buffers(setups, seeds=seeds)`; reset then reseed logs a spurious interrupted game.
- Focus convention: resolution payments (ward/"unless pays") and off-battlefield activations focus `object_id`; battlefield activations focus `permanent.id`.
- Policy input readers bind either card-frame layout from checkpoint metadata and fingerprint their shared contract; other layouts need their writing revision.
- Native priority orders casts before pass; a sampled pass proves the retained prefix keeps all cast offers.
- Open-ended vocabularies (counters, subtypes, sets, used abilities, continuous/copy effects) belong in fact rows, never fixed columns.
- Stacked activations own chosen effects; encode effective abilities via `cards::tokens::public_activation`.
- Model rules/observations after the CR; project new public state to `Observation`, `Experience`, `PolicyInput`, `text_observation`, and Academy in the same PR (append enum discriminants or omit-empty wire fields).
- Suspended `Decision` continuation frames are acting-seat-only and bind a live parent's `source`; test waiting-seat visibility on public surfaces (stack, `PolicyInput`, `DecisionContext`, `recent_events`).
- Record reveals at their rules site and update the viewer ledger before moves/shuffles erase evidence. Deal unseen zones jointly under slot constraints; unexposed moves keep source zones.
- Face-down exile can emit `CardMoved` before look-at resolves — public board capture must honor `face_down`. Only `FaceDownExile` grants look-at permission, never play grants.
- Encode known `CardDefId` facts as `TokenKind::DefinitionRef`; public declarations read saved `CardDefId`s in `KnownDecklist::admit` and policy input. Test both viewers across zone moves.
- `PlayerConfig::new` bypasses submitted-deck admission; admission-rejection fixtures must call `.submit_to_world()`.

## State, identity, and performance

- Box cold fields (`Option<Box<...>>`) for `size_of` ceilings such as those in `flow/game.rs`, and box large `thread_local!` caches for Linux `dlopen` TLS. Keep hot tables such as `ZoneManager.slots` inline.
- Hold `ObjectId` for targets/events and `CardId` for ownership/"that card"; facts cross zone changes only via a `CarryOver` field citing CR 400.7, never hand-copied.
- Use dense `CardDefId`s in hot loops; key external hashes, fixtures, receipts, and replay/model boundaries by stable card key + definitions.
- Route `flow/` moves through `LatestAppearance` (`move_appearance`/`move_object_with_entry`), cessation through `cease_object` (LKI), and quiet transitions (meld) through `capture_object_move`.
- Departed-source consumers read LKI and `source_base`/`source_face`, never a later appearance's copy state; recorded predicates use `recorded_object_matches_predicate`.
- For a triggering object's controller, bind it in trigger `context` and read `TriggeringController` at resolution (live/LKI, CR 608.2h); reserve `TriggeringPlayer` for event-fixed players.
- Mutate `TrackedState` through focused methods with immutable fast paths. Mutable field access calls `DerefMut::invalidate_all` even when the field is `None`.
- Combat declaration queues and declined lists are not `TrackedState` writes and must never feed a layer, static, or trigger source.
- Definition-derived statics apply in definition order; granted statics keep acquisition order when attachments renew timestamps ([Layer 6](../docs/engine.md#layer-6-keyword-timestamps)).
- Card-definition AST types in `state/src` derive/implement `Walk` (`managym_state::walk`); readers walk the typed AST via `Visitor`, never `serde_json::to_value`.
- Duration-bounded changes ("until end of turn", etc.) are `Effect::ApplyContinuous` records (`state/effect.rs`), never `Permanent`/`Player` fields.
