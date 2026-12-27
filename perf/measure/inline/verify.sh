set -eu
q=.lf/scratch/perf/measure/inline
sh "$q/build.sh"
sh "$q/pairs.sh" 4 8 16 steps
uv run --no-sync python "$q/check.py" 4 8 16 steps
sh "$q/states.sh"
uv run --no-sync python "$q/check_probes.py"
uv run --no-sync python "$q/check.py" waltz-deaths inside-information
sh "$q/engine.sh"
sh "$q/cards.sh"
sh "$q/pairs.sh" search
uv run --no-sync python "$q/check.py" search
