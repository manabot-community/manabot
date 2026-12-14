Read when the change touches the 17Lands pool corpora (`experiments/tla_corpus.py`, `tla_pools.py`, `manabot/recipes/limited_pools.py`).

## Arrive with nothing

Clone the branch under `.runs/`, copy the built `managym/_managym*.so` into it,
set `PYTHONPATH` to the clone and `MANABOT_DATA_CACHE` to an empty directory.
Then fetch (`doppler run -p manabot -c prd -- python -m manabot.data fetch …`)
and run the snippets under "Limited pool corpora" in `docs/deck-building.md`.
Repeat the documented fetch to verify the installed bytes are reused. To
exercise probe decks with the native engine, take two held-out decks from
`manabot.eval.probe_decks.deck_populations("spm")[0]`, reset a
`managym.Env(player_policies=("random", "random"))` with their `Deck.player()`
setups and call `step(None)` to play.

## Rebuild and compare

`tla_corpus <out> --source-dir experiments/data/<set>/corpus-v1 --expansion <X>
--event-type <T> --all-trophies`, then `tla_pools`; `cmp` both with the fetched
files. SPM is `OM1` `PickTwoDraft`. `--held-out` is 100 for FIN, TMT and HOB, and a
tenth of all trophies (not of the playable pools) for MSH and SPM. A rebuild of
`corpus.json` differs in `card_def_id` and `world` once the card set grows.

## Failed downloads

Point `--url` at a localhost server that sends half the dump, then drops or
hangs. Rerun without `--url`; a leftover `.partial` must be overwritten.
