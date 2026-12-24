# Stage 0 ($0 M4 Max Gates) — Execution Plan

All commands run **sequentially** on this Apple M4 Max (128 GiB RAM) with **zero Colab / RunPod GPU spend (`$0`)**.

Before EVERY MLX command, verify no other local MLX eval is running and RAM has >= 16 GiB free:

```sh
pgrep -fl 'python.*(etude(\.eval| eval)|run_value_lens|stage0_m4_gates)' || true
```

## Execution Order (`experiment-run`)

### 1. Gate 1B Pre-Audit — Standard Leakage & `max_actions=64` Overflow Check (~2 min)
```sh
MANABOT_EVAL_DEVICE=mlx OMP_NUM_THREADS=1 MKL_NUM_THREADS=1 \
  doppler run -p loopflow -c prd -- \
  uv run --no-sync python -m experiments.stage0_m4_gates standard-audit \
    --out .runs/stage0_m4_gates --deals 16 --device mlx
```
Check `.runs/stage0_m4_gates/standard_audit.json` before Gate 1B tournaments: confirm `max_actions=64` overflow rate (if non-zero, document exact rate and overflow examples in the report).

### 2. Gate 1A + 1B — Unseen Limited (`DFT`, `EOE`, `TDM`, `ECL`) & Purged Standard Zero-Shot Evals (~15–25 min)
Use a study-specific local `ETUDE_TRACK_DIR` so smoke and full runs never collide (and publish outputs via `manabot.data` before reporting):
```sh
mkdir -p .runs/stage0_m4_gates/etude_track .runs/stage0_m4_gates/etude_out
ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx \
  ETUDE_TRACK_DIR="$PWD/.runs/stage0_m4_gates/etude_track" \
  ETUDE_OUTPUT_DIR="$PWD/.runs/stage0_m4_gates/etude_out" \
  OMP_NUM_THREADS=1 MKL_NUM_THREADS=1 \
  doppler run -p loopflow -c prd -- \
  uv run --no-sync etude eval experiments/stage0_m4_gates.py \
    --source "$PWD/.runs/stage0_m4_gates/etude_track"
uv run --no-sync python -m experiments.stage0_m4_gates summarize \
  --source "$PWD/.runs/stage0_m4_gates/etude_track" --out .runs/stage0_m4_gates
```
Note: `etude eval` downloads the pinned R2 checkpoints via `doppler run -p loopflow -c prd` and plays 15 tournaments (4 unseen sets × 3 + Standard × 3 = 1,920 replay-verified games).

### 3. Gate 4 — Non-`native-v4` External Anchors (91-Position Tactics + Local Forge AI) (~15–25 min)
```sh
MANABOT_EVAL_DEVICE=mlx OMP_NUM_THREADS=1 MKL_NUM_THREADS=1 \
  doppler run -p loopflow -c prd -- \
  uv run --no-sync python -m experiments.stage0_m4_gates anchors \
    --out .runs/stage0_m4_gates --tactics-backend mlx --forge-pairs 50
```

### 4. Gate 2 — One-Card-Swap Deck Oracle & `V_deck` Signal Gate (~25–45 min)
128 `Limited.build`-verified swaps (`48 TLA + 48 FDN + 32 DFT`: 96 matched + 16 off-color + 16 basic-land) × 16 shared opponents × 2 seats × 2 variants = 8,192 paired MLX `bf16` games under frozen `geo-fast-u2500`, followed by `V(s_0)`, `deck_stats + colored_sources`, and frozen RL `encode_card_rules` evaluation:
```sh
MANABOT_EVAL_DEVICE=mlx OMP_NUM_THREADS=1 MKL_NUM_THREADS=1 \
  doppler run -p loopflow -c prd -- \
  uv run --no-sync python -m experiments.stage0_m4_gates swap-oracle \
    --out .runs/stage0_m4_gates --opponents 16 --streams 64 --device mlx
```

### 5. Gate 3 — Train TLA Belief Models & Run 4-Way `flat32` Search-Lift Decomposition (~2–3 hours, resumable per deal)
First train `OpponentDeckHypothesizer` and `OpponentHandPredictor` strictly on TLA `train` (`fit`) pools and verify held-out NLL beats Uniform / Physical (~5 min):
```sh
OMP_NUM_THREADS=2 MKL_NUM_THREADS=2 \
  uv run --no-sync python -m experiments.stage0_m4_gates prepare-beliefs \
    --out .runs/stage0_m4_gates/beliefs --device mps
```
Then run the 4-way `flat32` (`beta=0.02`) vs raw decomposition on 128 held-out TLA deals (`208..335`, resumable via `search_decomp_deals.jsonl`):
```sh
MANABOT_EVAL_DEVICE=mlx OMP_NUM_THREADS=1 MKL_NUM_THREADS=1 \
  doppler run -p loopflow -c prd -- \
  uv run --no-sync python -m experiments.stage0_m4_gates search-decomp \
    --out .runs/stage0_m4_gates --champion tla-pure-rl-s91002 --deals 128 --device mlx
```

### 6. Publish Evidence & Write Report (`experiment-report`)
Copy summary JSONs (`standard_audit.json`, `gate1_summary.json`, `swap_oracle.json`, `search_decomp.json`, `anchors.json`, `belief_receipt.json`, `tactics_matrix/results.json`) into `experiments/data/stage0_m4_gates/`, publish via `doppler run -p manabot -c prd -- uv run --no-sync python -m manabot.data publish experiments/data/stage0_m4_gates`, populate `experiments/reports/stage0_m4_gates.md`, and update `experiments/ledger.tsv` if any standalone lever verdict is settled.
