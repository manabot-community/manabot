Read when changing policy admission, catalog binding or saved weights.

## Play an existing checkpoint

- Run `uv run --no-sync python -m pytest tests/model/test_pinned_pilot.py -q`.
  The [current pilot](../../docs/development.md#pinned-pilots) plays its recorded
  game. The v11 pilot must fail with v0.3.4 named as its last reader. Keep
  both checkpoints unchanged.
- On Apple Silicon, compare the hosted policy on one live decision with
  `tests/model/test_mlx_backend.py::test_hosted_default_matches_torch_on_a_live_decision`.
  Check the SHA-256 before comparing Torch and MLX.
- For vocabulary changes, exercise both card layouts in
  `tests/model/test_policy_checkpoint.py`. Moved words keep their learned
  rows. New words start at zero. A mismatched column list, a duplicate word
  key or an implicit architecture must fail admission.
- Use [the scoring example](../../docs/observation-and-model.md#score-a-decision)
  on the same seeded position before and after a change. Verify the ordered
  offers before comparing probabilities or signed values. Compare a policy
  bound to exact decks with those decks, and a world policy with submitted decks.

## Inspect Academy discovery

- Place a compatible policy and the v11 pilot under distinct names in one
  `MANABOT_RUNS_DIR`. Follow [Academy setup](academy.md#starting-academy-locally).
  Check `GET /api/opponents` and the Seat 2 registered policy menu. The old
  checkpoint should be disabled with a reason while the compatible policy
  can start a game. Check `/?opponent=<sha256>` with its matching decks.
- Check a malformed copy separately. Use the safetensors helpers in
  `manabot/policy/checkpoint.py` to change one entry in `writer_catalog.columns`
  while keeping the original arrays. Inspect the reason on the disabled row.
  If the reader rejects it before the model loads, no game should start.

## Resume and replay

Use a compatible save from the base revision in an isolated Loopflow checkout.
Check `managym._managym.__file__` before scoring and build extensions sequentially.
Keep the original files intact. On a copy, check training recovery with
`--resume`, recorded games with `managym academy replay` and incomplete
evaluation panels with `--status` and `--continue`. A portable policy loading
for play does not establish that training can resume. Compare the admitted
settings, input digest and sampling domain in the [run record](../../docs/training.md#run-record).

- For retained checkpoints, fetch the original files from `r2://manabot/jobs/<job>/<run>`
  (Doppler holds the R2 credentials), link them into one
  `MANABOT_RUNS_DIR` and check `/api/opponents` lists each `available`. Then
  open `/?opponent=<sha256>` and press Start game: the select arrives
  preset to `policy:<sha256>`. No sibling checkout keeps Playwright
  installed; `npm i playwright@1.61.1` in `.runs/<dir>/pw` (cached Chromium)
  and click `primary-action`, else the first `action-option`. Rebuild the
  extension after any merge from `main` first: a stale `.so` predates engine
  changes the checkpoint must bind against.
  World-bound ones need submitted decks outside Academy: pass
  `manabot.eval.head_to_head --opponent heuristic --matchup` an authored
  matchup with `"world":"world"`; a warm start needs `deck_source`
  (`UniformDecks`), `match=None` and the checkpoint header's
  `agent_hypers` and decision settings.
