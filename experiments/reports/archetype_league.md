# Archetype specialists and multi-policy league on 9-set Big Scene

**Exploratory two-stage study (pending execution).** Tests whether branching macro-archetype specialists (`aggro`, `midrange`, `control`) from the warm 9-set `W384L12_P6` generalist (`big_scene_9set_jace_r2/jace-geometric-fast@40902` `u2500` EMA, `77.17%` vs `native-v4`) creates behavioral and strategic headroom over homogeneous self-play, and whether training a generalist against a PFSP pool of those specialists—or co-evolving the specialists symmetrically—raises 9-set playing strength over matched homogeneous continuation.

## Design committed before scoring

- **Question:** (1) In Stage 1, do macro-archetype specialists trained on 80% their own archetype / 20% generalist anchor against the full within-set opposing field beat a matched homogeneous generalist on their target archetype's held-out deals, and how much do they forget off-archetype? (2) In Stage 2, does a warm generalist trained 1-seat against a PFSP pool of Stage 1 specialists + lagged generalists beat both matched homogeneous 2-seat self-play (at equal learner decisions and equal active GPU hours) and a matched 1-seat PFSP lagged self-play ablation without specialists? Does symmetric 1-seat-per-learner co-evolution push the specialists further than independent Stage 1 training?
- **Warm anchor and control:** Every arm branches from `big_scene_9set_jace_r2/jace-geometric-fast@40902` `u2500-ema` (`131.78M` decisions, `sha256=d108602d…`) with fresh Adam and WSD LR (`25u` warmup to `5e-5`, cosine decay to `1e-5`). Stage 1's control is `s1-generalist-control` (`800u`, `13.11M` decisions, 2-seat homogeneous self-play). Stage 2's controls are `s2-generalist-control` (`1,600u`, `26.21M` decisions, providing both equal-decision `u1200` and equal-wall-time `u1500/u1600` checkpoints) and `s2-generalist-self-pool` (`1,200u`, `19.66M` decisions, 1-seat PFSP lagged self-play without specialists).
- **Macro-archetype partition:** Within each of the 9 Limited sets (`FDN, VOW, FRA, TLA, FIN, TMT, MSH, HOB, SPM`), train pools split into three balanced groups (~33% each) with thresholds fit strictly on `train` and applied unchanged to `held_out`: `aggro` (lowest curve tertile by `mean_mv`), `midrange` (creature-heavy half of the remaining 2/3), and `control` (spell-heavy / high-curve half). Every game keeps both seats inside the same set (`same_family_prob=1.0`, `swap_odd_slots=True` for exact 50/50 play/draw).
- **Strongest confounds:** (1) Single training seed (`40902`) in this exploratory screen; (2) 1-seat collection performs ~2× as many environment decisions per learner transition as 2-seat self-play, which we account for directly via equal-wall-time `s2-generalist-control` checkpoints (`u1500`/`u1600`) alongside equal-decision `u1200`; (3) Stage 2's generalist gain could come from PFSP lagged self-play rather than specialist diversity, which `s2-generalist-self-pool` isolates directly.
- **Evaluation and cost cap:** Total Colab training cap is **≤ $25.00** (`$10.00` declared cap for 4 packed Stage 1 runs on `colab-g4-s8`, `$15.00` for 4 packed Stage 2 runs on `colab-g4-s8`). All held-out evaluations run locally at **$0** on M4 Max MLX (`bf16`, `ETUDE_EVAL_WORKERS=1`): 16 deals/set on progress ladders and 64 paired deals/set (`576` deals = `2,304` crossed games per endpoint/H2H pair) with per-archetype on-target and off-target slicing plus Real-Game Value Lens on contested held-out roots.

## League training dynamics

<!-- etude:league_dynamics -->

## Results

*Pending Stage 1 and Stage 2 training and local M4 Max MLX evaluation.*
