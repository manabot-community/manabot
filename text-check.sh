export PYTHONPATH=.
uv run --no-sync python -m pytest -q tests/semantic/test_text_observation.py -k corpse_dance --tb=short || {
uv run --no-sync python - <<'PY'
from tests.semantic.test_text_observation import priority_root,capture_text_decision, _choose
for option in ("Pay","Decline"):
 e=priority_root(("Corpse Dance",),("Swamp",)*5)
 for label in ["Cast",option,"Pay","Pay"]:
  d=capture_text_decision(e)
  print([a.description for a in d.actions], [l for l in d.text.splitlines() if l.startswith("S1") or l.startswith("Stage:")])
  if len([a for a in d.actions if label in a.description])!=1: break
  _choose(e,label)
PY
exit 1
}
