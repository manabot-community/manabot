set -e
function native_run { /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 RUSTC_WRAPPER=sccache "$@" }
function test_filtered {
 local binary
 binary=$(native_run cargo test --config profile.test.package.managym-engine.opt-level=0 --locked "$1" "$2" --no-run --message-format=json-render-diagnostics | jq -r 'select(.executable != null)|.executable')
 [[ -x $binary ]]
 shift 2
 native_run perl -e 'alarm 285; exec @ARGV' -- "$binary" --test-threads 2 "$@"
}
set -o pipefail
test_filtered -pmanagym-engine --lib layers:: mana::profile:: granting_an_ability_tracks fixed_entry_choice_mana mana_revision_reuses
test_filtered -pmanagym-cards --test=d_g marvin
