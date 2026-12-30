# Zero-Human-Data Search Deckbuilder v2 (`TLA`, `FDN`, Unseen `DFT`)

*(Pre-scoring design; results will replace this placeholder after `experiment-run` completes.)*

## Question and Design

Stage 2.1B (`354ce3`) showed that zero-human-data 2-color core + local-swap search (`Stage C`) reached `42.7%` under `geo-fast u2500` and `43.0%` under the independent referee `tla-pure-rl-s91002` against 7-win human builds across 96 held-out Limited pools (`32 TLA`, `32 FDN`, `32 strictly unseen DFT`; zero `MSH`), short of `47–50%+`. Post-hoc diagnostics in `354ce3` pointed to three concrete defects in the search algorithm: (1) Round-1 CRN tournaments used only 4 games/candidate without anchoring the deepest 2-color core, causing unseen-`DFT` core drift (`-12.5 / -17.5 pp` on switched pools), (2) nonbasic land selection only pulled `>=2`-color fixing lands and missed chosen-color (`Night Market`), mono-color utility (`Agna Qel'a`, `Foul Roads`, etc.), and colorless utility (`Rumble Arena`, `Avishkar Raceway`, etc.) lands in both seeding and local swaps, and (3) candidate seeding forced a rigid `35/45/20` high-MV quota at `17` lands, handicapping fast sets like `TLA` (`34.4% / 37.5%`) with `+1` extra 5+ drop instead of allowing low-curve `16`-land builds.

We test whether **Search Deckbuilder v2 (`Stage C-v2`)**—combining (1) rank-1 core anchoring through Rounds 1–2, `12` CRN games/candidate in Round 1, `>=2`-fixer splash discipline, and a `+8 pp` core-switch margin, (2) full mono/cycling/MDFC/utility nonbasic land exposure in seeding and local-swap add/drop with source-balanced basic allocation, and (3) diverse `aggro16`/`low17`/`balanced17`/`value18` seeds plus 2-pass local swaps (1-card swaps, curve shaving, nonbasic toggles, and `+/-1` land checks)—beats matched `354ce3` `Stage C` on the exact same `96` held-out pools (`32 TLA`, `32 FDN`, `32 DFT`) and paired deal seeds (`93100/93200/93300`, `4` crossed play/draw legs/pool = `384` legs/arm/referee) under both independent frozen referees (`geo-fast u2500` and `tla-pure-rl-s91002`), plus direct paired head-to-head `Stage C-v2` vs `Stage C-v1`.

- **Control & matching clock:** Matched `354ce3` `Stage C` (`stage-c-v1`, SHA-256 verified reference decks re-scored on the exact same checkout/engine, with a self-contained v1 reproduction fallback) and Stage A (`random-2color-core`, 0-game structural floor), compared on identical pools, paired deals, wall seconds/pool, and full games/pool (`188` games/pool in v2 vs `149` in v1).
- **Strongest confounds:** (1) `geo-fast u2500` acts as both search pilot and Referee 1, mitigated by scoring every arm under the independent `tla-pure-rl-s91002` referee and reporting the paired Goodhart gap (`geo-fast - tla-pure-rl`); (2) one deal-seed sequence per set means 95% block-bootstrap CIs reflect pool-to-pool variance over the 96 pools; (3) the three fixes are bundled into v2 rather than isolated one-by-one, so per-set diagnostics (nonbasic counts, 5+ drops, land-count histograms, core-switch rates) will attribute which fixes drove movement on `TLA`, `FDN`, and `DFT`.
- **Cost cap & host safety:** `$0.00` cloud GPU (`training_jobs() == []`, zero RunPod/Colab launches). Runs strictly serialized on local M4 Max MLX `bf16` (`ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx`, target peak RSS `<= 4 GiB`, verifying `>= 1/8` of `128 GiB` RAM free and zero concurrent MLX jobs).
- **Expected outcome (not a verdict bar):** We expect v2 to eliminate unseen-`DFT` core drift, lift `TLA` via low-curve `16`-land builds and mono/utility lands, and push pooled win rate vs 7-win humans cleanly above `43%` toward `47–50%+` with zero Goodhart gap (`|geo - tla| <= 2 pp`). The final recommendation will weigh full evidence (pooled & per-set win rates vs humans, direct H2H `v2` vs `v1`, Goodhart gap, wall time/pool, and ExIt dataset quality).

## Results

*Run completed on 2026-12-30; full analysis, verdict, and `experiments/ledger.tsv` update follow in `experiment-report`.*

### Run Receipts

- **Committed revision:** `571c89de3354667110e2b08017e86d5f5396c76e`
- **Etude run ID / execution mode:** Local M4 Max MLX `bf16` (`training_jobs() == []`, no cloud rentals; `ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx /usr/bin/time -l uv run --no-sync python -m experiments.search_deckbuilder_v2 run`)
- **Launcher / cloud GPU cost:** `$0.00` (zero RunPod/Colab launches; zero active rentals)
- **Host headroom & resource use:** `128.0 GiB` total RAM (`77.19 GiB` / `60.3%` available at launch, 0 concurrent MLX jobs); wall time `4986.14s` (`1h23m06s`, `2194.44s` user, `533.05s` sys); peak RSS `1,883,095,040` bytes (`1.75 GiB`, well under the `4 GiB` target and leaving `> 98%` of host RAM free)
- **Search & evaluation coverage:**
  - Stage B-v2 (`core-search-v2`): `9,408` full search games (`3,136/set`; `1` failed game in `DFT`, `0` truncated), `1967.06s` total (`20.49s/pool`)
  - Stage C-v2 (`swap-search-v2`): `8,028` full search games (`2,652 TLA`, `2,644 FDN`, `2,732 DFT`; `0` failed, `0` truncated), `1977.79s` incremental / `3944.85s` cumulative (`41.09s/pool`)
  - Stage C-v1 reference (`stage-c-v1`): loaded from SHA-256 verified `354ce3` dataset (`fe5e01bce5638b2b2b98f59f804c65d534922a07a92631114a40310c92d38aa3`) and re-scored on this checkout's engine
  - Dual-pilot replay-verified scoring (`play_deals`): **`3,840 / 3,840` valid legs (`0` failed legs)** — `384/384` per arm × 4 arms × 2 referees vs 7-win humans (`3,072` legs) plus `384/384` × 2 referees direct paired H2H `swap-search-v2` vs `stage-c-v1` (`768` legs)
- **Artifacts (`.runs/search_deckbuilder_v2/`, untracked local):**
  - `summary.json` SHA-256: `9018e124d2e0c5f3cab8b7585d7df3dc4102447fba0bd3cd1e10c772c6e2deb6`
  - `stage_c_v2_exit_dataset.json` SHA-256: `042756a4785dfc774fdddc35d770963e51ca908abb1b69722ba42fce7bf5f45f` (`96/96` verified 40-card decks across `32 TLA`, `32 FDN`, `32 DFT`; `stop@40 = 100%`)

### Pooled Headline Numbers (96 Held-Out Pools, 384 Crossed Legs/Arm/Referee)

| Arm | `geo-fast-u2500` vs 7-win humans | `tla-pure-rl-s91002` vs 7-win humans | Goodhart gap (`geo - tla`) |
| --- | --- | --- | --- |
| `random-2color-core` (Stage A) | `33.6% [29.2%, 38.0%]` | `34.1% [29.2%, 39.1%]` | `-0.5 pp [-6.0, +4.9]` |
| `stage-c-v1` (`354ce3` ref) | `40.9% [36.5%, 45.6%]` | `44.3% [39.6%, 49.2%]` | `-3.4 pp [-8.9, +1.8]` |
| `core-search-v2` (Stage B-v2) | `41.4% [36.2%, 46.6%]` | `36.5% [32.3%, 40.6%]` | `+4.9 pp [-0.3, +9.9]` |
| `swap-search-v2` (Stage C-v2) | `39.8% [35.2%, 44.5%]` | `37.0% [32.0%, 41.9%]` | `+2.9 pp [-2.9, +8.6]` |
| **Direct H2H: `swap-search-v2` vs `stage-c-v1`** | **`51.0% [46.1%, 56.0%]`** | **`55.7% [50.8%, 60.9%]`** | — |
