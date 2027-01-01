# Plan: Standard Constructed RL — Warm Limited Transfer (`experiments/standard_warm_start.py`)

## Outcome & demo

Deliver a verified, launch-ready Standard Constructed RL experiment (`experiments/standard_warm_start.py`) backed by a canonical deduplicated 88-deck MTGTop8 Standard corpus (`experiments/data/standard/corpus-v1/corpus.json`, 87/88 maindecks and sideboards admitted at `origin/main` `3dc4f8fc0c`), complete with a `$0` M4 Max full-metagame safety & zero-shot baseline audit of `big_scene_9set_jace_r2/jace-geometric-fast@40902` (`u2500-ema`, `W384L12_P6`). Training compares three matched-compute 2-seed arms (`warm-standard-pure`, `warm-standard-mix`, `cold-standard`, `4.0h` active GPU time each, `<= $15` cap) using **weights-only warm transfer with a fresh AdamW optimizer and fresh WSD warmup/plateau LR schedule, while warm arms hold the parent's mature `tau`**, compared at the largest update all six runs reached, and evaluated on in-meta Standard, strictly held-out unseen Standard archetypes (`>=36` swaps away) + late-event lists (`>=5` swaps away), and Limited retention (`TLA, FDN, DFT`; `MSH` excluded).

**Headless acceptance demo:**
```bash
uv run --no-sync etude check experiments/standard_warm_start.py \
  && uv run --no-sync python -m pytest tests/recipes/test_standard_corpus.py tests/training/test_standard_warm_start.py -q \
  && uv run --no-sync etude smoke experiments/standard_warm_start.py \
  && MANABOT_EVAL_DEVICE=mlx OMP_NUM_THREADS=1 MKL_NUM_THREADS=1 \
     uv run --no-sync python -m experiments.standard_warm_start audit --deals 32 --out .runs/standard_warm_start
```
Passes when:
1. `etude check` validates all 6 training jobs (`<= $15` total cap) and all eval/report declarations cleanly offline.
2. Unit tests prove zero `<=4`-swap leakage between `train` and (`held_out_archetype`, `held_out_late`), exact `managym.admit_decklists` admission (87/88), `GEO_FAST_U2500` warm-start weight rebinding with empty AdamW state, and 80/20 Standard+Limited `DeckSchedule(same_group_prob=1.0)` isolation.
3. `etude smoke` executes 1-update CPU self-play for all 3 arms (smoke configs set `use_pretrained=False`, as in `experiments/credit_assignment_forks.py`) + local eval + report build with exit code 0. The warm rebind itself is proved by the unit test in item 2.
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
| `StandardCorpus` / `StandardDeck` (`manabot/recipes/standard_corpus.py`) | **survives** (new internal module, off `PUBLIC_MODULES`, no `__all__`) | Frozen Pydantic corpus schema with provenance, explicit `"→"` arrow-label resolution, `<=4`-swap connected-component IDs, `train` / `held_out_archetype` / `held_out_late` splits, and `manabot.data` manifest `Input` helper. Mirrors `manabot/pools.py` + `manabot/recipes/limited_pools.py`. |
| `scripts/standard_corpus.py` | **survives** (small CLI script) | Reproducibly builds `experiments/data/standard/corpus-v1/corpus.json` from the frozen 88-deck sample (`import-sample`) and optionally refreshes broader MTGTop8 Standard events (`capture-mtgtop8`, 5s crawl delay) without blocking offline work. |
| `experiments/standard_warm_start.py` | **survives** (experiment entry point) | Declares the 3-arm × 2-seed matched-compute `TrainingJob`s, dual `EvalJob`s (in-meta Standard, held-out archetypes, held-out late, Limited retention), `Report`, and the local `$0` `audit` entry point. |
| `experiments/reports/standard_warm_start.md` | **survives** (reader-first report) | Pre-launch `$0` metagame audit + zero-shot `geo-fast-u2500` baseline, structured to receive post-training results cleanly. |
| `StandardCluster` | **deleted** (review) | A cluster is a group-by on `StandardDeck.cluster_id`; a second type would spell the same fact twice. |
| Tier-weighted Standard deck roster | **collapsed** into `UniformDecks` | Repeat each `train` list `weight` times (`113` entries across the 45 `train` lists in 22 clusters) inside one `"standard"` group with unique `entry_ids` `sampling="uniform-independent-v1"` and `decklists="closed"` (the parent and `tla_trophy.settings` both train closed; `UniformDecks` defaults to open). Preserves exact cluster tier weights + flex-slot variety with zero Rust/training changes. |
| 80/20 Standard + Limited mix | **collapsed** into `DeckSchedule(same_group_prob=1.0)` | 5 groups (`"standard"`, `"FDN"`, `"TLA"`, `"FIN"`, `"VOW"`) with weights `(0.80, 0.05, 0.05, 0.05, 0.05)`. Independent Standard seats allow mirrors. Limited seats always share a set. No cross-format pairings. |
| Fresh optimizer + fresh WSD LR schedule on warm init | **collapsed** into `SelfPlay.pretrained` + `WsdSchedule` | Passing published `00002500-ema.safetensors` via `run.input("pretrained")` loads weights with empty AdamW state, `counts.updates=0`, `counts.learner_transitions=0`, fresh EMA, `warmup_transitions=25*16384`, and `WsdSchedule(peak_lr=1e-4, final_lr=1e-5)` plateau. The zeroed clock also drives `tau` (`DampedPolicyLearning.rates`), so warm arms set `tau_scale=PARENT_TAU (0.0067), tau_power=0.0` to hold the parent's endpoint; `cold-standard` keeps `tau_scale=0.1, tau_power=0.3`. |
| Matched-compute clock | **collapsed** into the u50 checkpoint grid | Exact quota makes every update 16,384 learner decisions. Runs stop at `max_training_seconds=14_400`; arms are compared at the largest u50 checkpoint all six reached. `updates=4_000` is a ceiling that cannot bind. |
| `smoke` / `summarize` CLI subcommands | **deleted** (review) | `etude smoke` already runs train + eval + report from each job's `smoke=` config; the zero-shot parent baseline is ordinary `eval_jobs` seatings played by `etude eval`; breakdowns are report panels over seating tags. Only `audit` (admission table + overflow/token-error probe) survives as a local entry point. |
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
  - `experiments/standard_warm_start.py` — consumed by `etude check/launch/smoke/eval/report` and the local `audit` entry point. Missing R2 credentials fail explicitly on checkpoint fetch (`MissingCredentials` / `EtudeError`); smoke configs set `use_pretrained=False`, so `etude smoke` needs no R2 access.
  - `experiments/data.manifest.json` — updated with `experiments/data/standard/corpus-v1/corpus.json` (plus optional `experiments/data/standard_warm_start/audit_v1.json` evidence after Pass 4).
  - `experiments/reports/standard_warm_start.md` — reader-first report wired into `report()`.
  - `tests/recipes/test_standard_corpus.py`, `tests/training/test_standard_warm_start.py` — unit & offline contract tests.
  - **Untouched:** `PUBLIC_MODULES`, `managym/` Rust engine, `manabot/training/loops/self_play.py`, `manabot/policy/`, `academy/`.

---

## Boundaries & security

- **Training compute & spend cap (`<= $15.00` total):**
  - 3 arms × 2 seeds (`40901, 40902`) = 6 runs, each stopped at `max_training_seconds=14_400.0` (4.0h active GPU time), `updates=4_000` ceiling (must not bind; `W256L12_P6` reached u2670 in 5h under exact quota), `checkpoint_every=50` + `checkpoint_every_seconds=3_600.0`, `max_hours=5.0`, `max_usd=Decimal("2.45")` (`6 × $2.45 = $14.70 <= $15.00`), `max_attempts=6`.
  - `Resources(vram_gb=20, ram_gb=16, vcpus=4)` fits 2/2 on `rp-l40s-p2`, 1/1 on `vast-4090-s2`, and 4/4 on `rp-pro6000-s8`.
  - Rental cost splits by dominant resource share: at template ceiling prices a 20 GiB job is ~`$0.68/h` on `rp-l40s-p2` and ~`$0.69/h` on `rp-pro6000-s8`, i.e. ~`$2.75` for 4.0h, over the `$2.45` cap. Before launch, `etude launch --quote` must show each run under `$2.45` for 4.5h; an `over_budget` stop makes that run unmatched, never silently shorter.
  - Six 20 GiB jobs do not share one host (4 fit `rp-pro6000-s8`), so seconds are not comparable across runs with different co-tenants. Prefer three `rp-l40s-p2` pairs, each pairing different arms of one seed; the update-matched comparison holds on any placement.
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

- Pass 1 complete in `e779f3bf9d` — published `standard/corpus-v1` (87/88 admitted, 45/14/28 by split, minimum distances 36/5, 83 tests passed). `manabot/recipes/standard_corpus.py` returns `deck_source, deck_schedule = build_standard_training_roster(corpus, limited_anchor_sets=ANCHOR_SETS if mixed else ())`; group sizes (113, 14899, 7859, 11825, 9633). Use the lowest admitted deck ID per cluster for balanced eval and all 23 admitted labels for audit.

- Pass 2 built in `6f019d37ba`, `9ea55bc911`, `52a657ce2` — AdamW at 0.01 decay, six jobs ($14.70), paired panels, report, audit CLI. Real cached parent rebind, rates, grid, 64 unique pairs/set (DFT rotates after 50), replay, CPU parity, package boundaries, public API, Ruff and Etude check passed. Three local single-update Etude training runs and smoke report passed. Smoke evaluation followed in Pass 3.

- Pass 3 complete in `16131080a0`, `af163aece0`, `2545d2a1cc` — CPU smoke eval 3/3 and report passed. MLX strict audit 0/21,799 over 64 (peak 62), but 768 verified native-v4 games found 4/72,984 parent decisions clipped (peak 97, all damage assignments). Scores 73.4% / 66.5% / 65.2%. See `experiments/reports/standard_warm_start.md` and published `experiments/data/standard_warm_start/`. No rentals. Use scoped training-only quotes by job. L40S at $1.09/h failed the cap even split in half for 4.5h, Blackwell rejected and Vast unavailable. Requote before any approved launch.

---

## Review targets

Built review, 2026-12-31 (`.lf/scratch/concept-review.html`). Earlier targets 4 (closed lists, 64 deals) and 5 (no duplicate surface) are met and dropped. All three below are edits to `experiments/standard_warm_start.py`; make them in one commit, since any edit to that file changes the eval environment digest.

1. **`PARENT_TAU` is the parent's `tau`.** `0.0067` is not: it places the parent's 131,781,371 learner decisions (checkpoint metadata `bc.counts`) on the default 160M horizon. The parent's report says `tau` followed the standing 4,000-update iteration schedule, giving `0.1 / (1 + 2500/4000 * 9999) ** 0.3 = 0.00726` at u2500. Confirm the schedule kind from the parent run's saved settings (`etude source` / run record for `big_scene_9set_jace_r2/jace-geometric-fast@40902`); if it cannot be read, use the report's statement. Derive the constant in code (as `experiments/credit_assignment_forks.py:184` does) instead of a literal, assert the derivation in `tests/training/test_standard_warm_start.py`, and correct the value in `experiments/reports/standard_warm_start.md` and `experiments/README.md`. Warm arms still return that value at zero and at the horizon; cold still returns `0.1` at zero; LR identical across arms.
2. **Arm-vs-arm follows the same clocks as every anchored comparison.** In `_comparisons`, each pair of arms per seed plays at the common update (tag `train-matched-h2h-{a}-{b}`) and at endpoints (`train-endpoint-h2h-{a}-{b}`), on the `train` panel, 64 deals. `report()` gets a matched curve per pair and the headline reading uses it. Extend `test_shared_grid_ignores_hourly_saves_and_keeps_full_endpoints` to count `3 * 2 * 64` matched H2H seatings at u100.
3. **Cap equals the brief's and the quote is recorded against it.** `max_usd=Decimal("2.50")` (`6 x 2.50 = 15.00`). Requote each arm on `rp-l40s-p2` with the report's loop (quote only, no rental) and record per-run cost and the hours Etude priced in the report's launch section. A fitting quote is a launch gate for a person, not for this loop: if none fits, record the number and stop there.

After the edit, replay the three local baseline tournaments (`.lf/scratch/local-eval.sh`; check free RAM and no other MLX process first; 140 s last time) and update the tournament IDs in the report only if they changed.

## Deferred findings

For `ship-review`; none blocks the outcome.

- `peak_lr=1e-4` on warm weights is the other half of the reset `archetype_league` (`732aa6`) recorded as harmful (`-5.25 ± 3.87 pp`, one seed, in-distribution, LR and `tau` changed together). Kept because the brief asks for it and it keeps LR identical across arms. A `5e-5` warm arm is a separate outcome (~$5 for two seeds).
- Fresh `tau` could help exploration of the 4,105 zero-initialized words. If warm arms trail `cold-standard` on new-card-heavy archetypes at the common update, a fresh-`tau` warm arm is the first rerun to try.
- `Resources(vram_gb=20, ...)` departs from `tla_trophy.training_resources` (16 GiB) on the parent's 17.19 GiB peak. Promote the observed peak into `training_resources` as a separate outcome once these runs record theirs.
- `checkpoint_learner=False` makes later forks from these endpoints weights-only; `etude continue` still resumes from the rolling save.
- Publishing `corpus-v1` to R2 freezes split membership under that name; a changed holdout is `corpus-v2`.
- `archetype_league.md` is cited as evidence but exists only in Task `732aa6`'s checkout.
- **AdamW decay on idle rows (approval asked, `questions.md` #16).** Decoupled decay shrinks every parameter by `1e-6` per optimizer step with or without gradient. At ~16 steps per update over 1,500-2,700 updates, word rows absent from Standard decks shrink 2-4%; in `warm-standard-pure` that is most Limited-only cards and it reads as forgetting in the retention panels. The parent trained with plain Adam. Flip before launch is `adamw_weight_decay=None` in `build_settings`; after launch it is a full rerun. If kept, say in the report that no arm is the standing recipe.
- Mix arm's 80% is of games, not decisions; Limited games are shorter.
- If recorded VRAM peaks come in under 16 GiB at exact quota (the parent's 17.19 GiB was at ~52,700 decisions per update), use `tla_trophy.training_resources` so six runs share one PRO 6000 and seconds become comparable.

---

## Docs written (`write-docs`)

- [docs/deck-building.md](../../docs/deck-building.md#standard-constructed-corpus) — documents `manabot.recipes.standard_corpus` (`load_standard_corpus`, `admit_standard_corpus`, `playable_standard_decks`, `build_standard_training_roster`, `standard_corpus_input`), `StandardDeck` schema and split-leakage invariants, runtime `managym.admit_decklists` admission, and `scripts/standard_corpus.py` + `manabot.data publish`.
- [experiments/README.md](../../experiments/README.md#standard-constructed-warm-start-experiment) — adds `standard_warm_start.py` to the Etude experiment table and documents `etude check` / `etude smoke`, the local `$0` MLX `audit` probe vs `etude eval` zero-shot baseline boundary, the three arms, evaluation panels, and `--quote` / launch / report commands.

### Details settled & open questions from writing docs

- **Settled surface naming (`manabot/recipes/standard_corpus.py`):** Expose both `admit_standard_corpus(corpus, *, include_sideboard=False)` (returning admitted + rejected breakdown for `audit` and tests) and `playable_standard_decks(corpus, split=None, *, include_sideboard=False)` (returning `tuple[StandardDeck, ...]`, mirroring `playable_population_pools`).
- **Settled `audit` vs `etude eval` boundary:** `audit` runs only the 88-deck `admit_decklists` table and `>= 64`-game neural `geo-fast-u2500` overflow/token-error probe (`action_overflow="error"` vs `512`), writing JSON under `--out`. The `$0` zero-shot `geo-fast-u2500` vs `native-v4` baseline across the three Standard splits is played by `etude eval` over the pinned-parent seatings in `eval_jobs(state)` (Pass 3 still records both into `experiments/reports/standard_warm_start.md`).
- **Open design question (pre-launch budget vs `4.0h` window):** `max_usd=Decimal("2.45")` (`$14.70 <= $15.00`) conflicts with `4.0h` active time (`4.5h` billed) at ceiling prices on `rp-l40s-p2` (~`$0.68/h` -> ~`$3.06`) or `rp-pro6000-s8` (~`$0.69/h` -> ~`$3.11`). Before launching, if `etude launch --quote` exceeds `$2.45/run`, should we (a) reduce `max_training_seconds` (e.g. `3.25h`–`3.5h`) to stay under `$15.00`, (b) raise `max_usd` to `~$3.10/run` (`~$18.60` total, within the `$25` repo cap) to keep `4.0h`, or (c) target `vast-4090-s2` only when quoted `<= $0.54/h`? (Alongside existing open approval item `questions.md` #7: holding `PARENT_TAU = 0.0067` vs resetting `tau` to `0.1` on warm arms.)

## Pass 2 implementation findings

The standing learner creates Adam, contrary to the AdamW assumption above. A fresh pretrained policy alone cannot select AdamW. Extend the internal damped learner settings and self-play construction to select AdamW with 0.01 decoupled weight decay across all arms. This supersedes the self_play.py exclusion, keeping existing recipes on Adam. The new learning field serializes explicitly. Legacy Adam digests and saved settings remain resumable. Etude smoke overrides configuration only and still verifies declared inputs before training, so offline execution needs the parent bytes in the Manabot cache alongside the corpora.
