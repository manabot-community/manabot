set -e
cd managym
log=../.lf/scratch/interaction.log
cargo test -p managym-engine -p managym-cards --lib --test h_l --test s_z --no-run >$log 2>&1 || { tail -50 $log; exit 1; }
for suite in managym_engine h_l s_z; do
 exe=$(sed -n "s/.*(\(.*deps\/$suite-[^)]*\)).*/\1/p" $log)
 perl -e 'alarm 285; exec @ARGV' -- "$exe" buyback --test-threads 1
done
