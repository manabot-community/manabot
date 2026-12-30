#!/bin/bash
set -eu
lock_native() {
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 RUSTC_WRAPPER=sccache "$@"
}
run_check() {
 local label="$1"
 shift
 local log=".lf/scratch/compress-$label.log"
 echo "Running $label"
 lock_native perl -e 'alarm 285; exec @ARGV' -- "$@" >"$log" 2>&1 || { tail -45 "$log"; return 1; }
 tail -3 "$log"
}
binary() {
 uv run --no-sync python -c 'import sys,json; [path,] = [rec["executable"] for rec in map(json.loads,sys.stdin) if rec.get("executable") and rec["target"]["name"]==sys.argv[1]]; print(path)' "$1" <.lf/scratch/compress-binaries.jsonl
}
case "$1" in
build)
 lock_native cargo test --manifest-path managym/Cargo.toml --no-run --message-format=json-render-diagnostics -p managym-engine --lib -p managym --test rules_tests --test conformance_tests -p managym-cards --test catalog --test observability --test n_r >.lf/scratch/compress-binaries.jsonl
 ;;
cards)
 run_check otj "$(binary n_r)" otj:: --test-threads 2
 ;;
engine)
 d=managym/target/debug/deps
 run_check engine "$(binary managym_engine)" state_edit cast_window_after_cast unidentified_casts_count another_spells_cast_this_turn --test-threads 2
 run_check rules "$(binary rules_tests)" cr_citations oracle_rulings mechanic_rulings --test-threads 2
 run_check catalog "$(binary catalog)" --test-threads 2
 run_check observability "$(binary observability)" --test-threads 2
 run_check conformance "$(binary conformance_tests)" --test-threads 2
 run_check printings "$(binary managym_cards)" printings:: --test-threads 2
 ;;
python)
 lock_native uv run --no-sync python scripts/build_managym_extension.py > .lf/scratch/compress-extension.log 2>&1 || { tail -20 .lf/scratch/compress-extension.log; exit 1; }
 run_check infra uv run --no-sync python -m pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q
 run_check batch uv run --no-sync python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv
 run_check census uv run --no-project python scripts/rulings_census.py --set otj
 run_check qa uv run --no-sync python scripts/judge_qa_census.py check
 run_check text uv run --no-sync python -m pytest tests/semantic/test_text_observation.py -k 'label or every_observed_field' -q
 run_check model uv run --no-sync python -m pytest tests/model/test_input_readings.py -q
 run_check api uv run --no-sync python scripts/public_api.py check
 ;;
esac
