set -e
cd managym
cargo test -p managym-cards --test catalog --test m --test s_z --test observability --no-run 2>../.lf/scratch/cards-build.log || { tail -80 ../.lf/scratch/cards-build.log; exit 1; }
for suite in catalog m s_z observability; do
 exe=$(sed -n "s/.*(\(.*deps\/$suite-[^)]*\)).*/\1/p" ../.lf/scratch/cards-build.log)
 case $suite in
 catalog) export MANAGYM_CARDS_FORMAT=write; filter=data_files_are_canonical;;
 m) filter=shallow_grave;;
 s_z) filter=corpse_dance;;
 observability) filter=every_static_and_cost_variant;;
 esac
 perl -e 'alarm 285; exec @ARGV' -- "$exe" "$filter" --test-threads 1 || true
done
