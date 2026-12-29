set -eu
d="$PWD/.lf/scratch"
native() { /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 "$@"; }
measure() { native perl -e 'alarm 285; exec @ARGV' -- /usr/bin/time -l "$@"; }
