set -e
bash .lf/scratch/states.sh --sizes 4,8,16 --layers actions,step,observe,characteristics,hypothesize "$@" >.lf/scratch/full.jsonl
