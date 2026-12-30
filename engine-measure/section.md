## Engine-measure at `1bd0d85ec0`

One slice for `engine-implement`. Keep the card-perf base `933554deaa` fixed. The candidate adds the stress recipes and mana follow-up to `b6c340e53b` with no further engine changes.

### Slice 1 — Skip subtype work when no grant can apply

**Hypothesis.** The Tomb added per-spell subtypes to `managym/src/flow/statics.rs`. On the curated decks, spell pricing still asks about every spell on the stack, and layer predicates look up controllers and merge empty type lists for individual cards. Both paths show up in the uninstrumented search profile.

**Remove the unnecessary work.** Short-circuit the stack scan at the caller when `state.effects.is_empty()` or the stack is empty. Preserve the independent global board feature. In `off_battlefield_matcher`, decide once per scan if either global vector has entries and if effects exist. With neither, borrow the empty slice and skip `spell_controller`, its departed-spell lookup and the per-object merge. Only a global addition needs the controller. Keep object-specific additions when global lists are empty, and combine both without duplicate subtypes when both apply. Use the existing effect table and the caller's layer context. No extra cache, persisted flags, new layer reads or changes to visibility.

**Focused checks.** In debug, run `the_tomb_of_aclazotz` in `managym-cards --test h_l`, `leyline_of_transformation` in `--test d_g` and the matching `managym-engine` policy tests for a foreign caster and both layouts. Cover a Tomb spell with a simultaneous global type addition, its printed types, the unrelated spell beside it, and removal from the stack. Retain face-down exile and departed spell behavior. Re-run both ordinary release benchmarks and the seven recipes below. Require identical ordered actions, scores, work and digests, with `skip_trivial`, observations and debug assertions intact. Compare retired instructions against this head and the fixed base. Revert if search does not improve reproducibly, steps regress materially or behavior shifts.

### Measurements

Reused the card-perf baseline and ran a fresh head/base pair on this Mac with the same two locks, sccache, two build jobs, two Rayon threads and workspace selection documented below. The base was a fresh archive of `managym` and `content`. Ran uninstrumented release binaries directly under `/usr/bin/time -l`. Timings exclude lock waits. Logs, profiles and diagnostic scripts are in `.lf/scratch/engine-measure/`.

| Ordinary workload | Base instructions | Head instructions | Change | Base / head wall metric |
| --- | ---: | ---: | ---: | --- |
| Steps | 26,307,194,349 | 26,185,178,835 | −0.464% | 60,295 / 60,881 steps/s |
| Search | 285,972,595,010 | 287,317,075,769 | +0.470% | 23.711 / 24.431 s |

All non-timing fields matched the previous two pairs, including ordered action counts and full score hashes. No caps. Steps digest `143573614047661880` over 119,452 decisions in 512 games. Search seeds 1–3 returned `315857608085864485`, `4742163620004439216`, `17561986124750677614` over 40 decisions each and 6,400 / 6,912 / 6,464 simulations.

- Separate `sample` runs at 1 ms for the first second of steps and 20 seconds of search also matched. Steps led with `Observation::permanent_data` (63/721 base, 57/708 head) and memmove (45, 53). Search had 14,900 / 14,854 main-thread samples. Leading individual leaf symbols were `priority_actions` (532 / 538), memmove (499 / 483) and board evaluation (350 / 326). No evidence for changing those shared paths here.
- The layer card matcher had 25 / 63 leaf samples and `added_creature_types` 9 / 14. All 14 head samples came through the matcher. The new `stack_spell_has_added_subtypes` had 15, 13 from `unpriced_spell_cost_with` and two from `payable_spell_branch`. Small sample counts locate the calls but cannot attribute the full 1.34B extra instructions.
- In a separate temporary head archive, `count.py` added frequency counters only. Both workloads matched all non-timing fields. Search made 4,417,060 stack checks, 3,960,428 with empty effects or an empty stack, zero hits. All 8,214,869 visible subtype candidate checks had empty global vectors and zero effects on the object. Only 2,937,060 had an entirely empty table. Avoid controller lookup even when unrelated effects exist. Steps including warmup showed 316,217 stack checks and 204,071 candidate checks, again no additions. No counter-build times entered the comparison.
- Repeated the seven-state command below and two allocation passes. All 486 rows agreed on work and outputs, digest `b315dc3be9181a76056ac4aed9c6f4582adb007b92ec20f79880c8030c7bee02`. Allocation totals varied in 54 rows between repeats of the same binary, so use work counts and behavior digests for parity.

