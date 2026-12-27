set -eu
root=$PWD
build() {
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 RUSTC_WRAPPER=sccache "$@"
}
cd managym
check_tests() {
  pkg=$1
  cd "$root/managym/$pkg"
  shift
  build cargo test --no-run --message-format=json "$@" > "$root/.lf/scratch/compress-build.jsonl"
}
run_test() {
  target=$1
  shift
  exe=$(uv run --no-project --offline python -c 'import json,sys
for line in sys.stdin:
 d=json.loads(line)
 if d.get("executable") and d["target"]["name"]==sys.argv[1] and d["profile"]["test"]:
  print(d["executable"])' "$target" < "$root/.lf/scratch/compress-build.jsonl")
  echo "Testing $target $*"
  perl -e 'alarm 285; exec @ARGV' -- "$exe" "$@" --test-threads 2 --quiet
}
check_tests cards -p managym-cards --test a_c --test d_g --test h_l --test m --test catalog --test observability --lib
run_test a_c blb::artifacts_and_auras
run_test d_g eld::charmed_sleep
run_test h_l iko::colossification
run_test m m11::sword_of_vengeance
run_test managym_cards printings::
run_test catalog
run_test observability
check_tests . -p managym --features fixtures,managym-test-support/fixtures --test conformance_tests --test rules_tests
run_test conformance_tests
run_test rules_tests oracle_rulings
run_test rules_tests mechanic_rulings --nocapture
run_test rules_tests cr_citations
check_tests src -p managym-engine --lib
run_test managym_engine state_edit
cd "$root"
build uv run python scripts/build_managym_extension.py
uv run --extra dev python -m pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q
uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv
uv run --no-project python scripts/rulings_census.py
uv run --no-project python scripts/judge_qa_census.py check
uv run --extra dev python -m pytest tests/semantic/test_text_observation.py -k 'label or every_observed_field' -q
uv run --extra dev python -m pytest tests/model/test_input_readings.py -q
