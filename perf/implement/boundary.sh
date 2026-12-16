set -eu
d=.lf/scratch/perf/implement
uv run --no-sync python - "$d" <<'PY'
from pathlib import Path
import sys
d=Path(sys.argv[1])
src=(d/"impending.rs").read_text().replace("    let index=first_action", """    let game=e.fixture_game_mut();
    let ids:Vec<_>=game.state.permanents.iter().flatten()
        .filter(|p| p.counter_count(CounterKind::Time)==5)
        .map(|p| game.state.permanent_of(p.object).unwrap()).collect();
    assert_eq!(ids.len(),r.size);
    for &id in &ids { assert_eq!(game.state.change_counters(id,CounterKind::Time,-4),Some(1)); }
    assert!(!game.characteristics(ids[0]).is_creature());
    let index=first_action""").replace("let count=env.fixture_game_mut().state.permanents.iter().flatten()","let g=env.fixture_game_mut(); let count=ids.iter()").replace("|p| p.counter_count(CounterKind::Time)==4","|&&id| g.state.permanents[id].as_ref().unwrap().counter_count(CounterKind::Time)==0 && g.characteristics(id).is_creature()")
(d/'boundary.rs').write_text(src)
PY
deps=managym/target/release/deps
/usr/bin/lockf -k /tmp/manabot-native-build.lock rustc --edition 2021 -O -L dependency="$deps" --extern managym="$deps/libmanagym.rlib" "$d/boundary.rs" -o "$d/$1/boundary"
