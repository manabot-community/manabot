# Zero-Human-Data Search-Based Deckbuilder Ceiling (`TLA`, `FDN`, Unseen `DFT`)

**Status:** Design committed before scoring (`$0.00` local M4 Max MLX sprint; zero Colab GPU spend; zero `MSH`).

## Question

Can zero-human-data test-time / evolutionary deck search over `managym.format.Limited` — jumping straight over the 4-color local minimum via **candidate color-core enumeration + CRN successive-halving tournaments + local-swap / land-count refinement** under our frozen 9-set champion (`big_scene_9set_jace_r2/jace-geometric-fast@40902` `u2500-ema`, `sha256=d108602d...`) — reach **>= 45–50% win rate vs. 7-win human builds** from the exact same pools on `TLA`, `FDN`, and strictly unseen `DFT` with **zero human decklists**?

## Design, Controls, and Matching Clocks

All four stages construct complete, legal 40-card Limited decks verified through `managym.format.Limited.available`, `can_stop`, `Limited.legal`, and `managym.check_decks` (`stop@40 = 100%`) over the exact same `96` held-out pools (`32` pools/set × `{TLA, FDN, DFT}`, zero `MSH`, identical pool split and deal seeds `93100/93200/93300` as Stage 2.1):

| Stage | Name | Role | Search Mechanism (Zero Human Decklists) | Games / Pool | Target Wall Clock |
| --- | --- | --- | --- | ---: | ---: |
| **A** | `random-2color-core` | Structural floor (control) | Deepest legal 2-color core: 23 random castable nonland spells + 17 lands (up to 4 on-color fixing lands + proportional basics). Isolates escaping 4-color soup (`~20%` Stage 2 Test 1 floor) with zero card-power signal. | `0` | `< 0.1 s` |
| **B** | `tournament-color-core` | Core selection | Up to `12` coherent builds across viable 2-color cores (diverse cuts) and 2-color+splash builds (where pool fixing exists), pruned by 3-round CRN successive halving (`12 -> 6 -> 3 -> top-2 + #1`) under frozen `geo-fast u2500`. | `~54` full | `~12 s/pool` (`~19 min`) |
| **C** | `core-plus-swap-search` | Full search ceiling | Starting from Stage B's top-2 surviving cores, `3` rounds of batched CRN local-swap + `16/17/18` land-count + basic-split refinement (neighbors scored against both elites to avoid mirror overfitting) + finalist playoff. | `~96` full (`~150` cum.) | `~21 s/pool` (`~33 s/pool` cum.) |
| **D** | `value-guided-core-search` | Speed / `V(s)` Pareto arm | Starts from Stage B's exact `12` candidates; uses early-horizon truncated CRN games (`max_steps=24`, critic `V(s)`) to prune `12 -> 3` cores and pre-filter `12` local-swap / `16-17-18` land neighbors before compact full-game playoffs. | `~96` trunc + `~24` full | `~7 s/pool` (`~12 min`) |

- **Reference baseline:** Stage 2 Test 1 (`c6186e`, PR #1283) pure-RL deckbuilders scored `16.5%–21.7%` vs. 7-win human builds at `T=1.0` (`4.1–4.2` spell colors).
- **Independent anti-Goodhart evaluation (`3,072` replay-verified games):** Every stage's `96` final decks play against the **7-win human build from the exact same pool** (`32` pools/set × `2` deals × `2` crossed play/draw legs = `128` games/set/stage) under **two independent frozen pilots**:
  1. `geo-fast u2500` (`big_scene_9set_jace_r2/jace-geometric-fast@40902`, `sha256=d108602d...`) — search pilot,
  2. `tla-pure-rl-s91002` (`post_plateau_exit/s91002-u1500-pure-rl@91002`, `sha256=64adcc14...`) — independent external referee.
- **Uncertainty:** Paired whole-pool 95% block-bootstrap intervals (`10,000` draws) on per-stage win rates, paired stage-over-stage deltas (`B-A`, `C-B`, `C-A`, `D-C`), and the anti-Goodhart gap (`geo-fast - tla-pure-rl`), keeping any failed legs in the denominator.
- **Reusable ExIt dataset output:** Winning Stage C 40-card builds saved to `.runs/search_deckbuilder_ceiling/stage_c_exit_dataset.json`.
- **Cost cap & hardware:** **`$0.00` GPU spend.** Local Apple M4 Max (`128 GiB` RAM, `ETUDE_EVAL_WORKERS=1`, `MANABOT_EVAL_DEVICE=mlx`, `bf16`, single MLX slot guard + `>= 1/8` free RAM check, `~1.25h` projected total wall clock).

## Strongest Confounds & Scope Boundaries

1. **Pilot Goodharting:** Searching under `geo-fast u2500` could exploit quirks of `geo-fast`'s play style rather than genuine Limited deck strength. Directly measured by the paired gap against external referee `tla-pure-rl-s91002` (`geo-fast - tla-pure-rl`).
2. **Draft-pool pre-selection:** 17Lands trophy pools (`39–42` cards) were drafted by humans already leaning toward 2 main colors (deepest 2-color pair averages `30–32` castable nonlands). Stage A directly isolates how much win rate comes purely from that 2-color pool structure before any search signal; Stage B/C/D measure the genuine search lift above Stage A. Sealed-pool search (90-card 5-color pools) would have a wider color-core search space and lower Stage A floor.
3. **Intra-pool tournament field:** Stage B/C/D score candidates against other legal builds from the same pool rather than an external metagame field. While 100% zero-human and self-contained per pool, narrow sideboard tech could theoretically over-index on the pool's own rival core; final scoring against the unseen 7-win human build tests true out-of-search deck quality.

## Results

*(Pending execution in `experiment-run`.)*
