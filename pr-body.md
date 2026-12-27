Before this change, the engine could not express five mechanics that the remaining WOE creatures need. A Role token created on several Rats kept only the first host, a `{X}` cost discount was re-read on every cast, "power or toughness equals the chosen number" and "shares a name with another permanent you control" had no predicate, and damage a creature had taken this turn was lost on regeneration or death. Now these 26 cards are in `woe.json` and their mechanics work as printed.

<!-- loopflow:task-pr-context:start -->
> [!NOTE]
> **Task:** WOE 8 — WOE creatures part 4 of 4 (26 cards) · c793e9
> **PR lifecycle:** The pull request is published for review; no Task settlement is requested.
<!-- loopflow:task-pr-context:end -->

## What changes

- **26 cards added** (WOE: 56 → 82), with printings in `woe.tsv`, Scryfall fixture rows, and Oracle ruling ledger rows.
- **Twisted Sewer-Witch:** `CreateToken` with `attach_to` now emits one token-creation event per selected host in one batch (`Game::attach_hosts`), so each Rat gets its own Wicked Role. The old code kept only the first host. Single-target attachments behave as before.
- **Will, Scion of Peace:** the generic `{X}` in a spell-cost change is fixed when Will resolves (CR 608.2h). Life gained later does not raise it, and repeated activations add up.
- **Talion, the Kindly Lord:** two new `SourceRelation` variants, `PowerEqualsChosenNumber` and `ToughnessEqualsChosenNumber` (CR 208.3). A noncreature spell without printed P/T never matches them. Talion triggers when a spell's mana value, power, or toughness equals the chosen number.
- **Yenna, Redtooth Regent:** new `SourceRelation::SharesNameWithAnotherPermanentYouControl`. It follows CR 201.2b for split names, excludes the candidate itself, and ignores same names controlled by opponents. Targeting and resolution both recheck it.
- **Tangled Colony:** new `ObjectProperty::DamageDealtThisTurn`, backed by `TurnState::damage_received_this_turn` and keyed by exact object identity. The total survives regeneration and leaving the battlefield, and clears at cleanup. It is recorded only when a card reads it (`HistoryReads::DAMAGE_RECEIVED_AMOUNT`), so games without such a card don't change.
- **Projection:** an additive `damage_received_this_turn` field on Observation permanent data, experience, `PolicyInput` (`TextTerm::DamageReceivedThisTurn`), text observation, and Academy's types. It is omitted when zero. Public-surface files touched: `managym/__init__.pyi`, `tests/public_api.json`, `protocol/experience-v1.schema.json`.
- **Token:** `token.sorcerer_role` added.

**Added to the model:** three `SourceRelation` variants (two for Talion, one for Yenna), one `ObjectProperty` variant, one `HistoryReads` bit, one `TurnState` field, and one `PolicyInput` term. Nothing is added to `Permanent` or `PermanentLki`.

**Local benchmarks (mini-heart, one run each, under contention):** `bench_steps` retired instructions were −0.64% vs the base commit and `bench_search` −0.11%. Stress and search digests matched. Treat these as noise-level results, not a speedup.

## Risks and limits

- Every WOE ruling for these cards now has a witness; the Troyan and Yenna copy-of-enchantment rulings were closed by directed tests.
- `academy/ui` `check` and `test` were not run locally because `node_modules` is absent. CI is the first run.
- The native extension must be rebuilt before local Python gates, because the checkout's `.so` predates the last sync.

## Post-merge checks

- `Engine Budget` CI timing on Linux, since the local numbers are contended.
- Academy UI `check` and `test` in CI, covering the damage-received display and the badge change.
