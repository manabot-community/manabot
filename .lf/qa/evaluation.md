Read when the change touches evaluation games, checkpoint input budgets, or replay output.

## Local evaluation and replay smoke

- Run local evaluation inside isolated `.runs/` directories and pre-create `ETUDE_OUTPUT_DIR` when writing replays:
  ```sh
  mkdir -p .runs/eval-out .runs/eval-track
  ETUDE_TRACK_DIR=.runs/eval-track ETUDE_OUTPUT_DIR=.runs/eval-out \
    uv run --no-sync etude eval experiments/<name>.py --source .runs/eval-track
  ETUDE_TRACK_DIR=.runs/eval-track \
    uv run --no-sync etude report experiments/<name>.py --source .runs/eval-track
  ```
- Keep a study-specific `ETUDE_TRACK_DIR` whenever a smoke tournament shares a name with a full tournament.
- On a high-RAM development Mac, use a small world-bound checkpoint and
  one CPU worker to exercise checkpoint loading and tournament resume.
  ```sh
  qa_dir="$PWD/.runs/eval-pilot"
  mkdir -p "$qa_dir/replays"
  OMP_NUM_THREADS=1 uv run --no-sync python - "$qa_dir/policy.safetensors" <<'PYTHON'
  import sys
  from pathlib import Path
  import torch
  from tests.fixtures.tiny_policy import save_tiny_policy

  torch.manual_seed(17)
  save_tiny_policy(Path(sys.argv[1]))
  PYTHON
  ETUDE_HOME="$qa_dir/etude" ETUDE_OUTPUT_DIR="$qa_dir/replays" \
    ETUDE_EVAL_WORKERS=1 OMP_NUM_THREADS=1 MKL_NUM_THREADS=1 \
    uv run --no-sync python -m manabot.eval.head_to_head \
    --candidate "$qa_dir/policy.safetensors" \
    --opponent heuristic --deal-seed 17 --out "$qa_dir/head-to-head" \
    --matchup '{"pack_key":"ur-lessons-vs-gw-allies","role_a":"ur_lessons","role_b":"gw_allies","world":"world"}' \
    --game-seconds 20 --device cpu --workers 1
  ```
  The first invocation delivers four legs. Repeat the evaluation command with the same
  output directory to read the stored deal without playing it again.
- Mark new source files with `git add -N <path>` and stage any source deletions before evaluation fixtures fingerprint tracked files.

## Throughput and precision checks

- Benchmark batched evaluation throughput with `experiments/eval_throughput.py`, comparing arms with prior wins enabled and matching `recommended_eval_precision` (selecting reference float32 explicitly for parity checks).
- Confirm all played games pass background Command replay verification and inspect `performance.json` rather than summing overlapping phase timers.

## Search and worker isolation

- For search parity, compare `scripts/bench_local_update.py --reference main --worlds 4 16`. Compact receipts omit scalar session audits, so compare them only when both sides retained them. Compare actions and the first differing digest index before calling digest drift a search regression.
- When interrupting local multi-worker evaluation, send `SIGINT` to the Python driver PID (not an outer `uv` wrapper) and confirm no orphan `ChildProcess` workers remain.

## State re-injection and value lens

- Run the [local handoff smoke](../../experiments/reports/state_reinjection.md#local-handoff-smoke) to exercise restart training, raw checkpoint export, and value-lens capture and scoring. Gray Ogre mirrors can produce no contested roots. On the same CPU checkpoint, `score --self-rollouts` should reproduce the parent table.
- To check the Etude report layout, train the `parent-u400` job with the CPU fixture in an isolated track, then run `etude report experiments/state_reinjection.py --source <track> --out <html>`. Without evals, the training panels appear below the unplayed-seating notes.
