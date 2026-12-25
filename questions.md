## experiment-review pass 1 (2026-12-24, headless)
- No reviewer was present to give a decision. The verdicts follow the brief's "strict kill gate": the pretrained-encoder question is rejected (frozen RL Scene, Card-JEPA, card-file cross-attention), and deck_stats+colored_sources is deferred. Promoting it changes checkpoint keys and needs approval of the architecture. Jack makes the final call at PR #1276 review.
- Removed the E0 IWAE Series from report(): its eval/held_out_nats/* keys are never logged by card_jepa.py, so the chart would render empty. The body tables carry E0.
