set -euo pipefail
export ETUDE_EVAL_WORKERS=1 OMP_NUM_THREADS=1 MKL_NUM_THREADS=1 OPENBLAS_NUM_THREADS=1 RAYON_NUM_THREADS=2
export MANABOT_EVAL_DEVICE=mlx
case "$1" in
 smoke) export MANABOT_EVAL_DEVICE=cpu; study="$PWD/.runs/standard_warm_start-smoke";;
 *) study="$PWD/.runs/standard_warm_start-review";;
esac
export ETUDE_TRACK_DIR="$study/track" ETUDE_OUTPUT_DIR="$study/out"
preflight() {
 date
 ps -A -o pid,rss,pcpu,comm | awk '$4 ~ /\/(rustc|ld|cargo|python[0-9.]*)$/ && ($2>120000 || $3>5)'
 if pgrep -x 'rustc|ld' || pgrep -f '^([^ ]*/)?python[^ ]* .*(etude.eval.worker|standard_warm_start audit|/etude eval|/etude smoke|[. ]mlx[. ])'; then
   echo 'another build or eval still active'; exit 1
 fi
 vm_stat | awk '/^Pages free:/{free=$3}/^Pages speculative:/{spec=$3}/^Pages purgeable:/{purg=$3}END{printf "unused %.2f GiB, purgeable %.2f GiB, 8 GiB peak budget, 16 GiB reserve\n",(free+spec)/65536,purg/65536;if((free+spec+purg)<24*65536)exit 1}'
}
preflight
case "$1" in
 smoke) /usr/bin/time -l uv run --no-sync etude smoke experiments/standard_warm_start.py --step eval --step report --source "$ETUDE_TRACK_DIR";;
 audit) /usr/bin/time -l uv run --no-sync python -m experiments.standard_warm_start audit --deals 32 --out "$study";;
 baseline) /usr/bin/time -l doppler run -p loopflow -c prd -- uv run --no-sync etude eval experiments/standard_warm_start.py --source "$ETUDE_TRACK_DIR";;
esac
