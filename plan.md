# Plan: Standard Constructed RL — Warm Limited Transfer (`experiments/standard_warm_start.py`)

## Outcome & demo

Deliver a verified, launch-ready Standard Constructed RL experiment (`experiments/standard_warm_start.py`) backed by a canonical deduplicated 88-deck MTGTop8 Standard corpus (`experiments/data/standard/corpus-v1/corpus.json`, 87/88 maindecks and sideboards admitted at `origin/main` `3dc4f8fc0c`), complete with a `$0` M4 Max full-metagame safety & zero-shot baseline audit of `big_scene_9set_jace_r2/jace-geometric-fast@40902` (`u2500-ema`, `W384L12_P6`). Training compares three matched-compute 2-seed arms (`warm-standard-pure`, `warm-standard-mix`, `cold-standard`, `4.0h` active GPU time each, `<= $15` cap) using **weights-only warm transfer with a fresh AdamW optimizer and fresh WSD warmup/plateau schedule**, evaluated on in-meta Standard, strictly held-out unseen Standard archetypes (`>=36` swaps away) + late-event lists (`>=5` swaps away), and Limited retention (`TLA, FDN, DFT`; `MSH` excluded).

**Headless acceptance demo:**
```bash
uv run --no-sync etude check experiments/standard_warm_start.py \
  && uv run --no-sync python -m pytest tests/recipes/test_standard_corpus.py tests/training/test_standard_warm_start.py -q \
  && uv run --no-sync python -m experiments.standard_warm_start smoke \
  && MANABOT_EVAL_DEVICE=mlx OMP_NUM_THREADS=1 MKL_NUM_THREADS=1 \
     uv run --no-sync python -m experiments.standard_warm_start audit --deals 32 --out .runs/standard_warm_start
```
Passes when:
1. `etude check` validates all 6 training jobs (`<= $15` total cap) and all eval/report declarations cleanly offline.
2. Unit tests prove zero `<=4`-swap leakage between `train` and (`held_out_archetype`, `held_out_late`), exact `managym.admit_decklists` admission (87/88), `GEO_FAST_U2500` warm-start weight rebinding with empty AdamW state, and 80/20 Standard+Limited `DeckSchedule(same_group_prob=1.0)` isolation.
3. `smoke` executes 1-update CPU self-play for all 3 arms (`warm-standard-pure` from a tiny synthetic `W384L12_P6` or local checkpoint, `warm-standard-mix`, `cold-standard`) + local eval + report build with exit code 0.
4. `audit` completes `>= 64` neural `geo-fast-u2500` MLX games across all 23 admitted archetypes with `0` runtime token / `NameScope` errors, records exact `max_actions=64` overflow rate per archetype, and writes the `$0` zero-shot baseline vs `native-v4` across all three Standard splits into `experiments/reports/standard_warm_start.md`.

---

## Live probes already verified at HEAD (`3dc4f8fc0c`)

- **`managym.admit_decklists` (88 lists from `eded45/sample_census.json`):** **87/88 maindecks** (tier weight 174/176 = 98.9%) and **87/88 main+sideboards** admit cleanly at `card_digest=ede25189fd78`. Only `e=93995 d=913720` (`Boros Dwarves`, weight 2) fails on `Kili the Resourceful` (HOB).
- **`GEO_FAST_U2500` warm-start admission:** Exact match to `tla_trophy.W384L12_P6` (`width=384, heads=6, depth=12, encoder="transformer", card_frames=False, program_depth=6, mlp_mult=4, backbone="rmsnorm_swiglu", program_encoder="rope_qk_norm"`), `PolicySpace(DecisionSettings(max_actions=64, action_overflow="first-legal"), card_frames=False)`, and `world_binding={"world_digest": ...}`. `PolicyCheckpoint.bind_rows` maps 7,748 shared words and zero-initializes 4,105 new words cleanly; `validate_agent_decks` passes on all 87 admitted maindecks.
- **Hard `max_actions` constraint:** `runtime.create_policy` rejects `pretrained` if `pretrained.space != space` (`max_actions=128` fails admission).
- **64-game CPU safety & token probe across all 24 raw archetype labels (11,241 decisions):** **0 decisions > 64** (`0.0000%`, `0/64` games), overall peak legal actions = **61** (60-card library search + pass), **0** `prepare` / `NameScope` token errors, **0** env errors. Keeping `max_actions=64, action_overflow="first-legal"` holds with zero engine or policy-admission changes; Pass 1 still verifies neural `geo-fast-u2500` trajectories under `action_overflow="error"` and logs per-archetype overflow rates.
- **Leakage-free split distances (87 admitted lists -> 51 `<=4`-swap clusters):**
  - `train`: 22 components, 45 lists, tier weight 113 (15 archetype labels across Aggro, Midrange/Combo, Control).
  - `held_out_archetype`: 7 components, 14 lists, tier weight 28 — **3 completely unseen archetypes** (`Dimir Aggro`, `Orzhov Amalia`, `UW Control`), **minimum swap distance = 36** to any training list.
  - `held_out_late`: 22 components, 28 lists, tier weight 33 — strictly late events (`95253, 95255, 95486`), including `Red Deck Wins`, `UR Aggro`, `Bant Airbending`, `Boros Tokens`, `Gruul Aggro` + late evolutions, **minimum swap distance = 5** (`>4`) to any training list.
- **Etude on-demand inventory:** `rp-l40s-p2` (44 GiB VRAM, 44 GiB RAM, 12 vCPU, `<= $1.50/h`), `vast-4090-s2` (22 GiB VRAM, 28 GiB RAM, 12 vCPU, `<= $0.65/h`), `rp-pro6000-s8` (80 GiB VRAM, 64 GiB RAM, 16 vCPU, `<= $2.75/h`), `rp-l40s-s6`. `W384L12_P6` peaked at 17.19 GiB VRAM / 6.72 GiB RSS in `big_scene_9set_jace_r2`, so `Resources(vram_gb=20, ram_gb=16, vcpus=4)` packs 2/2 on `rp-l40s-p2`, 1/1 on `vast-4090-s2`, and 4/4 on `rp-pro6000-s8`.

---

## Noun inventory

| Noun | Disposition | Rationale / target |
| --- | --- | --- |
| `StandardCorpus` / `StandardDeck` / `StandardCluster` (`manabot/recipes/standard_corpus.py`) | **survives** (new internal module, off `PUBLIC_MODULES`, no `__all__`) | Frozen Pydantic corpus schema with provenance, explicit `"→"` arrow-label resolution, `<=4`-swap connected-component IDs, `train` / `held_out_archetype` / `held_out_late` splits, and `manabot.data` manifest `Input` helper. Mirrors `manabot/pools.py` + `manabot/recipes/limited_pools.py`. |
| `scripts/standard_corpus.py` | **survives** (small CLI script) | Reproducibly builds `experiments/data/standard/corpus-v1/corpus.json` from the frozen 88-deck sample (`import-sample`) and optionally refreshes broader MTGTop8 Standard events (`capture-mtgtop8`, 5s crawl delay) without blocking offline work. |
| `experiments/standard_warm_start.py` | **survives** (experiment entry point) | Declares the 3-arm × 2-seed matched-compute `TrainingJob`s, dual `EvalJob`s (in-meta Standard, held-out archetypes, held-out late, Limited retention), `Report`, and local `$0` CLI (`smoke`, `audit`, `summarize`). |
| `experiments/reports/standard_warm_start.md` | **survives** (reader-first report) | Pre-launch `$0` metagame audit + zero-shot `geo-fast-u2500` baseline, structured to receive post-training results cleanly. |
| Tier-weighted Standard deck roster | **collapsed** into `UniformDecks` | Repeat each `train` list `weight` times (`113` entries across the 45 `train` lists in 22 clusters) inside one `"standard"` group with unique `entry_ids` and `sampling="uniform-independent-v1"`. Preserves exact cluster tier weights + flex-slot variety with zero Rust/training changes. |
| 80/20 Standard + Limited mix | **collapsed** into `DeckSchedule(same_group_prob=1.0)` | 5 groups (`"standard"`, `"FDN"`, `"TLA"`, `"FIN"`, `"VOW"`) with weights `(0.80, 0.05, 0.05, 0.05, 0.05)`. Guarantees 100% cross-archetype Standard games and 100% within-set Limited games, zero cross-format pairings. |
| Fresh optimizer + fresh WSD schedule on warm init | **collapsed** into `SelfPlay.pretrained` + `WsdSchedule` | Passing published `00002500-ema.safetensors` via `run.input("pretrained")` loads weights with empty AdamW state, `counts.updates=0`, `counts.learner_transitions=0`, fresh EMA, `warmup_transitions=25*16384`, and `WsdSchedule(peak_lr=1e-4, final_lr=1e-5)` plateau. |
| Opponent policy snapshot pool / PFSP | **deleted** (passed over) | Absent from `main` `SelfPlay`, and `archetype_league` (`732aa6`) showed 1-seat PFSP on `W384L12_P6` costs 2.3× more per learner transition, risks multi-model VRAM OOM, and trails homogeneous 2-seat self-play (`-2.15 pp` at `u300`). Homogeneous 2-seat self-play over the full tier-weighted Standard field replaces it. |
| `max_actions > 64` expansion / custom overflow wrapper | **deleted** (passed over) | Probe showed peak 61 actions (`0/11,241` overflows) across all 24 archetype labels, and `runtime.create_policy` enforces `pretrained.space == space`. Keep `DecisionSettings(max_actions=64, action_overflow="first-legal")` and log overflow rates in `audit`. |
| `StandardDeal` / `UnseenLimitedDeal` | **survives** (internal Pydantic configs in `experiments/standard_warm_start.py`) | Match configs for Standard cross-component pairings and Limited retention (`TLA, FDN, DFT`) pairings in `EvalJob`. |
| Migration-only pieces | *None* | No public API changes, no checkpoint format migrations, no compatibility shims. |

---

## Source of truth & affected surfaces

- **Canonical Standard corpus:** `experiments/data/standard/corpus-v1/corpus.json` published to `r2://manabot/` via `manabot.data publish`, pinned by SHA-256 + byte size in `experiments/data.manifest.json`.
  - **Schema invariants (enforced on load by Pydantic):**
    - Every deck records `deck_id`, `event_id`, `event_label`, `weight`, `source_label` (raw MTGTop8 string including `"→"`), `archetype` (canonical resolved name), `macro` (`"aggro" | "midrange_combo" | "control"`), `cluster_id` (`<=4`-swap connected component), `split` (`"train" | "held_out_archetype" | "held_out_late"`), `main`, and `sideboard`.
    - Validator asserts `min_swap_distance(train, held_out_archetype) > 4` and `min_swap_distance(train, held_out_late) > 4` and no component spans multiple splits.
    - Playability is NOT baked in as a mutable filter — `playable_standard_decks()` calls `managym.admit_decklists` against the installed engine so newly added cards automatically admit without editing the frozen corpus.
- **Canonical warm parent checkpoint:** `GEO_FAST_U2500` (`r2://manabot/jobs/big_scene_9set_jace_r2/jace-geometric-fast@40902/out/policies/00002500-ema.safetensors`, SHA-256 `d108602d94f5f6b9b2a5a1763571e0a9b9e3a51d80c555762d178e8cdcfda9ca`, `168,156,896` bytes), declared as Etude `Input(name="pretrained", ...)` for `warm-standard-pure` and `warm-standard-mix`.
- **Canonical Limited anchor & retention corpora:** Existing `manabot.recipes.limited_pools.corpus_input(pop)` for `FDN, TLA, FIN, VOW` (80/20 mix) and `TLA, FDN, DFT` (retention evals). `MSH` is excluded everywhere.
- **Affected surfaces & absent/error states:**
  - `manabot/recipes/standard_corpus.py` — consumed by `experiments/standard_warm_start.py` and unit tests. Missing local corpus raises `FileNotFoundError` with `manabot.data fetch` hint; SHA-256 mismatch raises `ValueError` (never silent fallback).
  - `experiments/standard_warm_start.py` — consumed by `etude check/launch/eval/report` and local CLI (`smoke`, `audit`, `summarize`). Missing R2 credentials fail explicitly on checkpoint fetch (`MissingCredentials` / `EtudeError`); `smoke` runs 100% offline using a tiny temporary synthetic checkpoint so CI/local validation needs no R2 access.
  - `experiments/data.manifest.json` — updated with `experiments/data/standard/corpus-v1/corpus.json` (plus optional `experiments/data/standard_warm_start/audit_v1.json` evidence after Pass 4).
  - `experiments/reports/standard_warm_start.md` — reader-first report wired into `report()`.
  - `tests/recipes/test_standard_corpus.py`, `tests/training/test_standard_warm_start.py` — unit & offline contract tests.
  - **Untouched:** `PUBLIC_MODULES`, `managym/` Rust engine, `manabot/training/loops/self_play.py`, `manabot/policy/`, `academy/`.

---

## Boundaries & security

- **Training compute & spend cap (`<= $15.00` total):**
  - 3 arms × 2 seeds (`40901, 40902`) = 6 runs, each capped at `max_training_seconds=14_400.0` (4.0h active GPU time), `updates=1_000` safety ceiling, `checkpoint_every=50` + `checkpoint_every_seconds=3_600.0`, `max_hours=5.0`, `max_usd=Decimal("2.45")` (`6 × $2.45 = $14.70 <= $15.00`), `max_attempts=6`.
  - `Resources(vram_gb=20, ram_gb=16, vcpus=4)` fits 2/2 on `rp-l40s-p2`, 1/1 on `vast-4090-s2`, and 4/4 on `rp-pro6000-s8`.
  - `GameErrorPolicy(threshold=0.25, window=100, warmup=100, max_game_actions=40_000, recover_capacity=True, unreadable_threshold=0.01)` matches `tla_trophy.py`.
  - `checkpoint_learner=False`, `checkpoint_weights="ema"` keeps per-checkpoint R2 artifacts at ~160 MiB instead of ~650 MiB while Etude rolling saves still preserve exact resume/continue state.
- **Local M4 Max `$0` eval safety:**
  - Sequential execution only (`ETUDE_EVAL_WORKERS=1`, `MANABOT_EVAL_DEVICE=mlx`, `OMP_NUM_THREADS=1`, `MKL_NUM_THREADS=1`).
  - Before any MLX run, verify no concurrent MLX eval process and `>= 16 GiB` free RAM (peak single-worker MLX RSS ~6–8 GiB on 128 GiB host, well within `>= 1/8` free RAM budget).
  - Never rent GPUs during build/kickoff/implement; leave launch-ready for `rp-l40s-p2` / `vast-4090-s2` / `rp-pro6000-s8`.
- **Security review (`lf security-review`):** Not required. No auth changes, no secrets written, no untrusted runtime input (optional MTGTop8 scraper in `scripts/standard_corpus.py` is offline/developer-invoked only, uses stdlib `urllib` with 5s crawl delay and explicit SHA-256 receipts, never invoked by training, eval, or CI).

---

## What goes

- **Deleted:** Nothing deleted on `main` (purely additive experiment + internal recipe module).
- **Explicitly excluded (do NOT add):**
  - No `PUBLIC_MODULES` edits and no `__all__` in `manabot/recipes/standard_corpus.py`.
  - No `MSH` anywhere in training mixes or retention evaluations (defect `4aa838`).
  - No per-experiment protocol JSON, serialized regime, digest check, or schedule test suite in `experiments/` (per `experiments/AGENTS.md`).
  - No custom 1-seat PFSP / opponent-pool training loop or `max_actions` policy-space fork.
  - No GPU rentals executed during build; no `Co-Authored-By:` tags in commits.

---

## Passes

### Pass 1: Standard corpus schema, builder script, and `manabot.data` publication (proves split & admission invariants)
- Create `manabot/recipes/standard_corpus.py` (off `PUBLIC_MODULES`, no `__all__`):
  - Pydantic types (`StandardDeck`, `StandardCluster`, `StandardCorpus`, `StandardSplit`, `MacroBucket`), deterministic `<=4`-swap clustering (`connected_components`), explicit `"→"` arrow resolution + macro classification, strict leakage-free split validator (`train`, `held_out_archetype = {Dimir Aggro, Orzhov Amalia, UW Control}`, `held_out_late`), `standard_corpus_input()`, `load_standard_corpus()`, `admit_standard_corpus()` (using exact `managym.admit_decklists`), and `build_standard_training_roster()` (tier-weighted `UniformDecks` + optional 80/20 `DeckSchedule` with `FDN, TLA, FIN, VOW`).
- Create `scripts/standard_corpus.py` (`import-sample` from `eded45/sample_census.json` + optional `capture-mtgtop8` helper) and generate `experiments/data/standard/corpus-v1/corpus.json`.
- Publish `experiments/data/standard/corpus-v1` via `doppler run -p manabot -c prd -- uv run --no-sync python -m manabot.data publish experiments/data/standard/corpus-v1` (updates `experiments/data.manifest.json` and populates `~/.cache/manabot/sha256`).
- Write `tests/recipes/test_standard_corpus.py`: verify `<=4`-swap clustering, zero split leakage (`min_dist >= 36` for unseen archetypes, `>= 5` for late events), exact `admit_decklists` counts (87/88 main + side, `Kili the Resourceful` sole failure), and `UniformDecks` / `DeckSchedule` group weights & `same_group_prob=1.0`.
- **Gate:** `uv run --no-sync python -m pytest tests/recipes/test_standard_corpus.py tests/test_public_api_contract.py -q`.

### Pass 2: Matched-compute training experiment & dual-eval declaration (`experiments/standard_warm_start.py`)
- Create `experiments/standard_warm_start.py`:
  - `Config(tla_trophy.Config)` with `arm: Literal["warm-standard-pure", "warm-standard-mix", "cold-standard"]`, `updates=1000`, `checkpoint_every=50`, `checkpoint_every_seconds=3600.0`, `max_training_seconds=14_400.0`.
  - `build_settings(config, pretrained=...)`:
    - `W384L12_P6`, `DecisionSettings(max_actions=64, action_overflow="first-legal")`, `batch_closure="exact-quota"`, `checkpoint_weights="ema"`, `checkpoint_learner=False`.
    - Fresh WSD schedule: `warmup_transitions=25 * DECISIONS_PER_UPDATE`, `WsdSchedule(peak_lr=1e-4, final_lr=1e-5)` plateau, `decision_schedule=LearnerDecisionSchedule(transitions=LARGE.updates * DECISIONS_PER_UPDATE)`, `tau_scale=0.1`.
    - `warm-standard-pure`: 100% Standard (`train`, 113 tier-weighted entries), `pretrained=run.input("pretrained")`.
    - `warm-standard-mix`: 80% Standard + 20% Limited (`FDN, TLA, FIN, VOW` at 5% each, `same_group_prob=1.0`), `pretrained=run.input("pretrained")`.
    - `cold-standard`: 100% Standard, `pretrained=None`.
  - `training_jobs()`: 3 arms × 2 seeds `(40901, 40902)`, `Resources(vram_gb=20, ram_gb=16, vcpus=4)`, `max_hours=5.0`, `max_usd=Decimal("2.45")` (`$14.70 <= $15` cap), pinned `GEO_FAST_U2500` + `standard_corpus_input()` + Limited `corpus_input(...)` inputs.
  - `eval_jobs(state)`:
    - In-meta Standard (32 balanced cross-component deals over the 22 `train` clusters) vs `geo-fast-u2500` and `native-v4` (+ arm-vs-arm endpoint H2H).
    - Held-out Standard unseen archetypes (32 deals over `Dimir Aggro`, `Orzhov Amalia`, `UW Control` vs each other & in-meta field) vs `geo-fast-u2500` and `native-v4`.
    - Held-out Standard late-event (32 balanced cross-component deals over the 22 late components) vs `geo-fast-u2500` and `native-v4`.
    - Limited retention (`TLA, FDN, DFT`, 32 held-out deals/set, `MSH` excluded) vs `geo-fast-u2500` and `native-v4`.
    - Every Standard seating carries archetype + macro tags (`arch:<slug>`, `macro:<bucket>`) for direct per-archetype and Control/Combo breakdowns.
  - `report()` wired to `experiments/reports/standard_warm_start.md`.
  - Local CLI subcommands: `smoke` (offline 1-update CPU smoke of all 3 arms including warm-start with fresh AdamW verification + local eval + report), `audit` (full-metagame `admit_decklists` + `>= 64` neural `geo-fast-u2500` MLX games under `action_overflow="error"` vs `512` + `$0` zero-shot baseline vs `native-v4`), and `summarize` (DuckDB per-archetype & macro-bucket win-rate breakdown from sealed eval parquet).
- Write `tests/training/test_standard_warm_start.py`: test all 3 arms' settings/schedules, warm-start fresh-optimizer invariant, `training_jobs()` budget/resources/inputs, `eval_jobs()` seating tags & `MSH` exclusion, and `etude check`.
- **Gate:** `uv run --no-sync etude check experiments/standard_warm_start.py && uv run --no-sync python -m pytest tests/training/test_standard_warm_start.py -q && uv run --no-sync python -m experiments.standard_warm_start smoke`.

### Pass 3: `$0` M4 Max full-metagame safety audit, zero-shot baseline, and reader-first report
- Verify host safety (`pgrep` no concurrent MLX evals, `>= 16 GiB` free RAM).
- Run `audit` with `ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx OMP_NUM_THREADS=1 MKL_NUM_THREADS=1`:
  - Full 88-deck admission table (maindeck & sideboard) and archetype weight table.
  - `>= 64` neural `geo-fast-u2500` games across all 23 admitted archetypes (stressing `Jund Sacrifice`, `4/5C Control`, `Orzhov Amalia`, `Dimir Control`, `UW Control`) under `action_overflow="error"` vs `max_actions=512` to verify peak offers, per-archetype overflow rate, and zero `NameScope`/runtime-token errors.
  - `$0` zero-shot baseline of frozen `geo-fast-u2500` vs `native-v4` across in-meta Standard (32 deals), unseen archetypes (32 deals), and late-event Standard (32 deals) — with per-archetype and macro-bucket (`Aggro`, `Midrange/Combo`, `Control`) win-rate tables.
- Publish audit evidence via `manabot.data publish experiments/data/standard_warm_start` and write reader-first `experiments/reports/standard_warm_start.md` (with exact launch command for `rp-l40s-p2` / `vast-4090-s2` / `rp-pro6000-s8`, zero GPU rentals performed).
- **Gate:** Full offline suite (`etude check`, `pytest`, `standard_warm_start smoke`, `test_public_api_contract.py`, `test_package_boundaries.py`, `ruff check`), clean git diff, ready to launch.
