## Engine measurement after sync (2026-12-26)

**Plan three independent experiments on Waltz of Rage.** The first two address repeated observation work during trigger ordering and resolution. The third addresses search after a land play. No measured win claimed yet. No change proposed to reveal receipts or to other DSK spells.

### Release comparison

The sync brought in compiled faces and read masks. Retain the original card-perf pair above. Rebuilt the same locked default workspace examples without the benchmark feature from the synced base archive `86bc346138` and candidate `fc4207749c` on this Mac, using sccache and both locks as above. Raw binaries, scripts and logs live under `.lf/scratch/perf/measure/` (called `p` below). Timings and retired instructions come from separate runs from the 1 ms `sample` profiles.

| Workload | Base | Candidate | Retired instructions, base → candidate |
| --- | ---: | ---: | ---: |
| Steps/s, base first | 64,869.5 | 63,839.5 | 25,457,690,233 → 25,763,153,004 (+1.20%) |
| Steps/s, candidate first | 65,068.6 | 65,182.5 | 25,426,210,733 → 25,427,544,374 (+0.0052%) |
| Search total / worst, s | 23.000 / 0.560 | 22.999 / 0.556 | 287,465,075,704 → 287,481,224,696 (+0.0056%) |

`check.py` compared every non-timing field against the original card-perf base, including both sampled runs. Identical 512 games, 119,452 steps, digest `143573614047661880`, 120 search replies, action counts, all three full BLAKE3 score digests and simulation counts as above. No caps. The first steps difference did not repeat. The profiles do not isolate a regression from the extra `paid_as` pass. Only 3/1,423 candidate step samples named `stack_revealed_hand_objects` or its closures (base 6/1,405), none in either search. Keep Beheld, Revealed, splice, copy exclusion and hand checks intact.

### Scaling and attribution

Ran `sh "$p/states.sh"` with the same eight states, sizes 4,8,16 and `cargo run --release --locked --features benchmark --example bench_states --manifest-path managym/Cargo.toml`. All 717 work records matched the earlier run and the separate allocation pass, digest `88109016ae18f57639068efcaeddc2ae4679919486fefafd062700135b41785d`. The focused `waltz-deaths --sizes 4,8,16 --layers step,actions,search` repeat gave digest `4e1397c9ccaa1a559004421245f9002996697bdfb45d0da477a5141a0c09189b`.

| Waltz measure | 4 deaths | 8 | 16 |
| --- | ---: | ---: | ---: |
| Initial resolution, µs | 19.75 | 28.67 | 47.88 |
| All 2N steps, µs | 83.04 | 205.42 | 602.75 |
| Same batch, focused repeat, µs | 83.75 | 205.33 | 600.83 |
| Allocations / bytes | 1,278 / 248,118 | 3,998 / 694,694 | 13,934 / 2,197,566 |
| Order choices / stacked rows shown across steps | 9 / 13 | 35 / 57 | 135 / 241 |
| Granted actions, µs | 0.96 | 1.67 | 3.08 |
| Granted search, µs / simulations | 830 / 24 | 2,113 / 40 | 6,163 / 72 |

The batch rebuilds one board at each size. A scratch driver linked against the uninstrumented release library replays the fixture's resolution path from a fresh fork with trivial skipping on. `waltz.sample` covers 4,096 bounded N=16 batches. Of 1,751 inclusive Env::step samples, 1,388 entered Observation::try_build. Only 10 samples named flush_triggers. `probe.rs` recorded every post-step state digest, scalar view, both seat views with history and continuation frames. `check.py` found one distinct token/text pair across 22 / 92 / 376 waiting and stacked trigger rows, with unique continuation indices within each ordering menu. The output itself grows quadratically. Keep every occurrence, response window, event context, grant and viewer boundary.

### Slice 1 — project equal trigger programs once per observation

- **Hypothesis.** ProgramProjection::of accounted for 447/1,751 step samples (222 in rules_tokens). The pending and stacked paths both call TriggerRule::shown, clone the body and re-encode the same two effects for each occurrence. At N=16 only 31 post-step observations have trigger rows.
- **Change and deletions.** In `agent/continuation.rs`, use the existing FramePrograms::write for shown, unconditional Program::Effects borrowed from the rule. Replace the duplicate projection assignments in append_private_frames and stack_frame with one writer. Let the two flow helpers expose a borrowed rule and modes after their existing visibility/catalog checks, so the common case skips the owned shown-body clone. Keep the full selected-mode and intervening-if projection for the other cases. Never copy a whole frame or persist a cache across viewers.
- **Check.** Compare each row against direct projection for adjacent equal bodies with different contexts, a differing body, a condition and selected modes. Run the continuation debug tests and `waltz_of_rage` tests. Require exact before/after views and lower resolution-batch instructions and allocations at N=16.

### Slice 2 — reuse identical delayed ability text within each menu or stack

- **Hypothesis.** TriggerDescriptions::describe accounted for 296/1,751 step samples. Its one-entry reuse excludes inline triggers. Waltz builds a cloned InlineTrigger for each death in `flow/triggers.rs::fire_delayed_trigger`. The probe found one menu label and one stack label across the batch.
- **Change and deletions.** In `agent/ability_description.rs`, remove the blanket inline exclusion for identical nonmodal delayed rules on the same named face. Compare the actual inline rule by value in the existing previous-entry check alongside face identity, ability index, X and triggering amount. Slot zero alone cannot identify an inline rule. Keep printed and inline cases distinct, skip unnamed/modal reuse and append grantor and viewer-specific event labels per occurrence.
- **Check.** Exercise consecutive equal and unequal delayed bodies on one face, different X/amount, different event references and a modal case in pending and stacked views. Run `trigger_descriptions`, `pending_ability_focus` and Waltz tests. Compare exact labels, order, visibility, allocations and batch instructions against slice 1 alone.

### Slice 3 — skip route building for land faces when no land play remains

- **Hypothesis.** At N=16, granted search costs 85.6 µs per simulation versus 34.6 at N=4. The uninstrumented `granted.rs` driver forks the settled position and calls flat_mc_scores(4,1,23,4) for 512 bounded trials. Of 2,004 sampled flat_mc_scores stacks, 1,115 included priority_actions_for_object and 758 included permitted_priority_casts or its closures. The 18 initial actions include 17 land plays. Each spends the only land play. The separate `land.rs` profile of those choices still found route enumeration in 38/369 Env::step samples.
- **Change and deletions.** In `flow/action.rs::priority_actions_for_object`, move the existing lazy window.land_available test ahead of permitted_priority_casts for land profiles. Reuse the same active-player and land_play_available rule on the direct hand path. Eliminate late rejection and unnecessary route construction for impossible land plays. Decide per face, never discard the whole object. Preserve alternative spell faces, extra/unlimited land plays, printed/granted flash, activation collection and overlapping route order. Avoid a new grant index or changes to timing rules.
- **Check.** Compare exact actions before and after playing each land, including a modal land/spell, extra plays and overlapping grants. Run `play_land`, `an_airbent_land` and Waltz debug tests. Require lower granted search instructions and time with all 6/10/18 choices, scores and 24/40/72 bounded simulations intact. Check ordinary hand casting for regressions.

### Remeasurement and engine-performance follow-up

Use the two-lock `native` command above for every build, test and driver. After the uninstrumented build and before the feature build replaces libmanagym.rlib, link `waltz.rs`, `granted.rs` and the view probe against the new library. Preserve the saved binaries. Example from repo root:

```sh
p="$PWD/.lf/scratch/perf/measure"
d=managym/target/release/deps
for name in waltz granted; do
  native rustc --edition 2021 -O -L dependency="$d" --extern managym="$d/libmanagym.rlib" "$p/$name.rs" -o "$p/$name.after"
done
native sh "$p/probe.sh" after
for n in 4 8 16; do cmp "$p/before.$n.views" "$p/after.$n.views" || exit 1; done
native /usr/bin/time -l "$p/waltz.after" 16 2048
native /usr/bin/time -l "$p/granted.after" 16 256
```

Whole-process reference counts including setup and forks are 23,747,167,213 and 24,384,599,839 respectively. Pair against saved executables in both orders. Repeat curated runs and stress checks, keeping all debug assertions, both card_frames layouts, skip_trivial and digests. Revert any slice without repeatable savings or with changed output.

**engine-performance, inherited.** On the curated matchup, permanent projection accounts for 200/1,405 base and 212/1,423 candidate step samples. Search priority enumeration accounts for 4,324/17,329 and 4,347/17,313 samples, with payment frames at 3,955 and 3,892 and layer_board at 2,064 and 2,065. These are inclusive counts. Keep general payment, layer and permanent work outside DSK. If investigating the inherited grant scans, replay `waltz-deaths` and compare to `inside-information` with mixed land/spell grants, requiring equal ordered offers and scores plus lower per-simulation cost. No additional Work under this Task's directive.
