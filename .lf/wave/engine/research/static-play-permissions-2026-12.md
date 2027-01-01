# Resolving a static play permission twice during payment

The `engine-performance` follow-up is to measure how many layer boards a
graveyard cast builds between paying its cost and recording its keyword.

`Game::commit_spell_payment` in [play.rs](../../../../managym/src/flow/play.rs)
resolves the selected permission for entry modifications and counters, then
installs the modifications. `cast_keyword` can resolve the same route again
through `cast_play_permission`. Static permissions read the layer board,
which the new effects can invalidate. The lookup path and Serra Paragon's
graveyard permission with an entry modification are unchanged from
`933554deaa`.

```sh
cargo run --release --features benchmark --example bench_states \
  --manifest-path managym/Cargo.toml -- tomb-permissions \
  --sizes 4,5,6,7,8,9,10,11,12,13,14,15,16 --layers search
```

At `1bd0d85ec0`, a 1 ms Mac sample of the example including setup had
27 of 528 samples under `cast_keyword → resolve_play_permission → layer_board`,
25 reaching `compute_board`. These inclusive counts locate work. They do
not establish how much can be saved. The four-step rollout digest was
`a854e0331c7bd7cc4bf809faa8250c49555ec72fe21dd03749a666fae9da33fd`.

Measure completed payments, since the first cast action can stop before
commit. Count board builds and compare against the Serra Paragon case
`a_spell_cast_from_the_graveyard_is_exiled_and_shares_the_turn_allowance`
in `managym-cards --test d_g`. Check whether a later mandatory read would
build the same board anyway. Any improvement must preserve keyword precedence,
alternative costs, exact source and slot, independent allowances, granted
abilities, counters, stack types, ordered actions and replay digests.
