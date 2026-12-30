#!/bin/bash
/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 RUSTC_WRAPPER=sccache cargo run --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- "$@"
