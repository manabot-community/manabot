---
extends: implement
---
## Card coverage

Read `managym/AGENTS.md` and `managym/cards/AGENTS.md` first.

- **Batch full slices; never launch child Work or Runs.** Check `## Review targets` in `.lf/scratch/plan.md` first (ahead of older pass logs). Complete one full slice per pass (one local primitive, 10–20 composing cards, or batched review fixes) with tests, witnesses, printings, and rulings before returning `iterate`; split bundled mechanisms in `plan.md` instead of stalling. Reshape cramped types rather than adding card-specific hacks. For a cross-engine refactor (solver, turn scheduling, replay, or observation schemas), mark `blocked_on` in `.lf/scratch/batch.tsv`, note the missing path, Oracle IDs, and started edits in `plan.md` for `code`, and keep building independent cards.
- **One CR concept, one type, the CR's word.** Give each new variant or field a `CR n.nx` cite and name it with that rule's noun. Add a fact rather than widening an existing one to cover a second rule. When a compact encoding departs from the CR's shape for speed, say which hot path in its doc comment; without one, model the CR fact.
- **Tests check the rules, not our reading of them.** For each shared mechanism and batch card, reproduce the scenarios Phase, Forge, and XMage test for it alongside our own in the affected card test roots.
- **Check every assigned slice.** On final handoff and review fixes (when a batch TSV exists), rebuild, refresh printings, and pass `uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv` before the rulings census; restore a lost TSV from the assignment.
- **Close Oracle rulings in batches.** Classify each WotC ruling in the [Oracle rulings ledger](../../managym/README.md#oracle-rulings-ledger) in batches — never one test and build per ruling. Check `--dump-missing` `existing_tests` for shared hashes, reserve `out-of-scope` for non-two-seat, table-procedure, or informational rulings, group new witnesses per set into one `cargo test -p managym-cards` build, and fix or mark (`#[ignore = "<id>: ..."]`) divergences.
- **Leave `review.jsonl` untouched on admission.** Only update `defects` in `.lf/wave/coverage/review.jsonl` for an open bug Task.
- **Keep rules and model contracts intact.** Preserve complete offers under `skip_trivial`, exact replay/fork identity, viewer privacy, stable policy input columns, and retired tokens in `managym/src/cards/token_renames.rs` (`tests/model/test_pinned_pilot.py` at zero drift). Project every new mechanic's live runtime state into `Observation`, `PolicyInput`, `text_observation`, and `Academy`, plus `known_decklist` for hidden info.
- **Keep `.lf/scratch/plan.md` useful downstream.** Keep `## Shared mechanisms` and `## Stress shapes` current through review and `card-perf`. Run [handoff checks](../../docs/development.md#card-batch-handoff-checks) locally on the final slice or review-fix pass — never defer committed fixtures, rulings, or Python checks to CI.
