# Execution Plan: Archetype Specialists & Multi-Policy League (`experiments/archetype_league.py`)

## Hardware, Budget & Eval Policy
- **Training:** Colab ONLY (`--rent colab-g4-s8` preferred, `--rent colab-l4-4x-s2` fallback), **<= $25.00** total cap (`$10.00` Stage 1 + `$15.00` Stage 2). Set `etude limit set archetype_league --max-usd 25` before launching.
- **Warm anchor:** `big_scene_9set_jace_r2/jace-geometric-fast@40902` `u2500-ema` (`sha256=d108602d94f5f6b9b2a5a1763571e0a9b9e3a51d80c555762d178e8cdcfda9ca`, `168,156,896` bytes).
- **Evaluations:** Local M4 Max MLX ONLY at `$0` (`ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx`). Always check `pgrep -fl 'python.*(etude(\\.eval| eval)|run_value_lens)'` first and wait if another local eval is active.

## Stage 1 — Archetype Specialists (Headroom Probe)
1. Push branch commit (`git rev-parse HEAD`) and set spending ceiling:
   ```sh
   doppler run -p manabot -c prd -- uv run --no-sync etude limit set archetype_league --max-usd 25
   ```
2. Quote and launch the 4 packed Stage 1 jobs (`s1-generalist-control`, `s1-specialist-aggro`, `s1-specialist-midrange`, `s1-specialist-control`, `800u` each, 4-wide on one `colab-g4-s8`, `max_hours=11.9`, `$2.50/run`):
   ```sh
   MANABOT_LEAGUE_STAGE=stage1 doppler run -p manabot -c prd -- uv run --no-sync etude launch \
     experiments/archetype_league.py --revision "$(git rev-parse HEAD)" \
     --rent colab-g4-s8 --source r2://manabot/jobs --quote
   MANABOT_LEAGUE_STAGE=stage1 doppler run -p manabot -c prd -- uv run --no-sync etude launch \
     experiments/archetype_league.py --revision "$(git rev-parse HEAD)" \
     --rent colab-g4-s8 --source r2://manabot/jobs
   ```
3. Wait for Stage 1 completion (`etude status` / `etude wait`), then run local M4 Max MLX evals (after checking `pgrep`):
   ```sh
   ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx doppler run -p loopflow -c prd -- \
     uv run --no-sync etude eval experiments/archetype_league.py --source r2://manabot/jobs
   ```
4. Read Stage 1 per-archetype on-target vs off-target H2H (`held_out_archetype_map()` in `experiments/archetype_league.py`) and verify specialist divergence/headroom + zero numerical errors.

## Stage 2 — Multi-Policy League (1-Seat Pool + Symmetric Co-Evolution)
1. Inspect the 3 Stage 1 `u800-ema` specialist checkpoints on R2 (`s1-specialist-{aggro,midrange,control}@40902/checkpoints/updates-800.json`) and populate `STAGE1_SPECIALIST_INPUTS` in `experiments/archetype_league.py` (with exact `name=f"s1-specialist-{arch}.safetensors"`, `key`, `sha256`, `size_bytes`, `uri`), commit and push.
2. Quote and launch the 4 packed Stage 2 jobs (`s2-generalist-control` to `1,600u`, `s2-generalist-self-pool` to `1,200u`, `s2-generalist-league` to `1,200u`, `s2-specialist-coev` to `600u`/specialist, `$3.75/run`):
   ```sh
   MANABOT_LEAGUE_STAGE=stage2 doppler run -p manabot -c prd -- uv run --no-sync etude launch \
     experiments/archetype_league.py --revision "$(git rev-parse HEAD)" \
     --rent colab-g4-s8 --source r2://manabot/jobs --quote
   MANABOT_LEAGUE_STAGE=stage2 doppler run -p manabot -c prd -- uv run --no-sync etude launch \
     experiments/archetype_league.py --revision "$(git rev-parse HEAD)" \
     --rent colab-g4-s8 --source r2://manabot/jobs
   ```
3. Run local M4 Max MLX evals (`ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx`) across all Stage 2 checkpoints (including equal-decision `u1200` H2H, equal-wall-time `u1200` vs `u1600` H2H, `s2-generalist-league` vs `s2-generalist-self-pool` ablation, and `s2-specialist-coev` vs Stage 1 specialists) plus Real-Game Value Lens on contested held-out roots.
4. Write full findings into `experiments/reports/archetype_league.md` and append ledger rows in `experiments/ledger.tsv`.
