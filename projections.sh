export PYTHONPATH=.
uv run --no-sync python -m pytest -q tests/verify/test_shared_effect_transport.py tests/env/test_engine_recording.py tests/semantic/test_text_observation.py -k 'exile_cast_replays or closed_graveyard_order or corpse_dance or (every_observed_field_has_llm_text and StackObject)' --tb=short
