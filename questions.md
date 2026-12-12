# Reversible assumptions (big_scene_9set_geometric_expansion)

- **Seed & packing:** 1 seed (`40902`) × 4 arms (`4 × 16 GiB = 64 GiB` VRAM) so all four arms pack onto one shared 96 GiB `colab-g4-s8` alongside sibling runs (`MTG-691`, `98287f`), with `colab-l4-4x-s2` as fallback if G4 returns 503. Classified as exploratory.
- **Projected geometric expansion pool subsample:** Early projected stages (`cards-64`..`cards-1024`) project 1,024 deterministic train pools per set (9,216 decks/stage, 115,258 total decks across 54 groups, 2.7 GiB admission peak RSS vs ~415k decks / ~10 GiB naive). Card-frequency ranking still uses all 69,178 train pools (equal-set normalized), and the final `full` stage uses all 69,178 unchanged real train pools, matching `flat-9set` and `set-by-set-9` identically.
- **WSD LR & tau:** `warmup_updates=25`, `peak_lr=1e-4`, `final_lr=1e-5` cosine decay (`u1501..2500` for `flat-9set`, `geometric-expansion-fast`, `set-by-set-9`; `u1751..2500` for `geometric-expansion-slow`). `tau` keeps standing `tla-v4`'s 4,000-update `IterationSchedule`.
- **set-by-set-9 cadence & order:** 100u per expansion stage (full 9-set pool at `u800`, closely matching `geometric-expansion-fast`'s `u750` and E1's 100u cadence) in E1/E3 + release order (`FDN -> VOW -> FRA -> TLA -> FIN -> SPM -> TMT -> HOB -> MSH`).
- **CRN progress probe:** `progress_probe_every=50`, `progress_probe_deals=63` (7 deals/set across all 9 sets = 252g/cell; 504g single-cohort, 1,008g two-cohort).
- **Held-out eval:** Playable held-out pools via `filtered_pool_pairing` (FIN/MSH/SPM have unsupported pools in raw held-out splits). 16 disjoint deals/set on the every-250u ladder; 32 disjoint deals/set at `u2500` vs `native-v4` and all 6 direct H2H pairs (32 disjoint deals = 64 pools, fitting inside FIN's 76 playable held-out pools).
- **Frozen R2 launch ID compatibility:** Ongoing Colab runs under `big_scene_9set_jace_r2` remain pinned to commit `ab5398067400` (`jace-geometric-fast@40902`, `jace-geometric-slow@40902`) and are mapped via `LAUNCH_ALIASES` in `experiments/big_scene_9set_geometric_expansion.py` so zero Colab hours or MLX eval results are orphaned.

- **Interim review:** The single-seed screen supports an interim readout while the curriculum verdict stays open. Keep existing Etude experiment metadata while the operational pause is in effect. The Python experiment file is part of the held eval source bundle, so the review edits are in the report and ledger.

> Training is paused (Colab hit 0 paid CU; Jack will restart on a second Colab account later). Do NOT rent RunPod or relaunch training right now — finish any local zsh MLX evals/interim report on existing R2 checkpoints and leave the queued Etude runs parked cleanly for resumption later.

This is the recorded operational direction. There is no adopt, reject, or iterate decision on the curriculum.

- Pass 2 review treats the completed u750 intersection as exploratory evidence about projected decks. Flat training remains the interim recommendation. Read-only Etude status and R2 checkpoint listings confirmed zero paid Colab compute units and no u1250 or later checkpoints. Resume only after Colab access and direction are available, then score the planned consolidation milestones and record the curriculum decision.
