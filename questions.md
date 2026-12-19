# Assumptions and reversible choices

1. **Graveyard ordering on simultaneous arrivals (CR 404.2, `tmp.corpse_dance`):**
   `ZoneManager.graveyard[player]` already stores cards in arrival order (top at `.last()`), and Forge (`SVar:NeedsOrderedGraveyard:TRUE`) and XMage (`CorpseDanceEffect` scanning the graveyard in arrival order) both read the most-recently-added creature card without adding graveyard-ordering decisions to unrelated games. To preserve unaffected replay/conformance digests and `engine_budget.py`, `slice-1` implements `ObjectSelector::GraveyardTopMatching` over `ZoneManager`'s existing ordered graveyard (plus gated `PolicyInput` graveyard order projection) without adding simultaneous-arrival graveyard-reordering prompts for ordinary games. If a later task requires explicit owner-chosen relative ordering for simultaneous graveyard arrivals (CR 404.2/404.3) when a graveyard-order card is in the deck, it can hook into `EventBatch` arrival ordering alongside `order_meld_arrivals` without changing `ObjectSelector::GraveyardTopMatching`.

2. **Leaving `.lf/wave/coverage/review.jsonl` untouched:**
   None of the 25 assigned Oracle IDs have existing rows in `.lf/wave/coverage/review.jsonl` and none are blocked or deferred. Per `docs/development.md` and `managym/cards/tests/cards/README.md`, card PRs leave `review.jsonl` untouched when admitting cards.
