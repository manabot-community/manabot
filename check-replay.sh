set -e
cd managym
cp src/flow/resolution_tests.rs ../.lf/scratch/before-probe.rs
trap 'cp ../.lf/scratch/before-probe.rs src/flow/resolution_tests.rs' EXIT
cat ../.lf/scratch/closed-probe.rs >>src/flow/resolution_tests.rs
cargo test -p managym-engine --lib --no-run 2>../.lf/scratch/probe-build.log || { tail -60 ../.lf/scratch/probe-build.log; exit 1; }
exe=$(sed -n 's/.*(\(.*deps\/managym_engine-[^)]*\)).*/\1/p' ../.lf/scratch/probe-build.log)
perl -e 'alarm 285; exec @ARGV' -- "$exe" graveyard_order buyback_is_public --test-threads 1 --nocapture
