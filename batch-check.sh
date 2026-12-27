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
check_tests cards -p managym-cards --test a_c --test observability
run_test a_c vren_rats_scale_with_each_other_rat lilypad_village_ blb::artifacts_and_auras_part_
run_test observability
check_tests . -p managym --features fixtures,managym-test-support/fixtures --test conformance_tests --test rules_tests --test pitfight_tests --test match_state_hash_tests
for t in match_state_hash_tests pitfight_tests conformance_tests rules_tests; do run_test "$t"; done
cargo fmt --all -- --check
