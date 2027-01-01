# Reversible choices recorded during headless kickoff (997be3)

1. **Representing `DamageLifeFloor` in `OrderReplacement` via `CandidateEffect::DamageLifeFloor` rather than migrating `tsp.angels_grace` to a new `ReplacementEffect` variant.**
   - *Why:* Preserves `0.4.x` `tsp.json` card definitions, `content_digest`, and `Modification::DamageLifeFloor` observation vocabulary while still giving Angel's Grace and any static `PlayerHas(DamageLifeFloor)` full CR 616.1 participation alongside `ModifyLifeLoss`.
   - *Reversibility:* Localized to `proposed_event.rs` and `record_vocabulary.rs`.

2. **Gating `damage_consequences` life-loss `ProposedEvent::LifeChange` emission on cold-board `BoardFeatures::LIFE_LOSS_REPLACEMENTS` rather than unconditionally emitting a `LifeChange` on every player damage event.**
   - *Why:* Keeps zero-replacement damage on the `batch.events.len() == 1` fast path (avoiding heap allocation on `EventGraph` and fixing `46d26e`'s O(hits × printed replacements) scan on boards like 16 Dauntless Dismantlers) and preserves byte-identical `EventLedger` / `state_digest` hashes on all existing `0.4.x` replays, conformance receipts, and benchmarks with multi-attacker combat damage.
   - *Passed over:* Unconditionally routing all player damage through `ProposedEvent::LifeChange`, which would alter `EventLedger` event order/count for 2+ simultaneous player hits on unaffected `0.4.x` replays and bypass the single-event fast path.
   - *Reversibility:* Removing the fast-path gate later (e.g., on a minor digest bump if 2+ attacker `LosesLife` trigger collapsing is desired globally) is a one-line change in `damage_consequences`.

3. **Waiting/syncing onto LCI 5 (`46d26e`, PR #1355) at the start of Pass 1.**
   - *Fact observed:* PR #1355 is currently `OPEN` (`MERGEABLE`, auto-merge enabled, 29/30 checks passed, `Rust Tests` `IN_PROGRESS`) and owns `ReplacementEffect::ModifyLifeLoss` and `Game::damage_life_loss`.
   - *Choice:* Pass 1 checks PR #1355 and runs `lf sync main` once merged (or `lf sync 46d26e` if still open), reproducing the three bugs on the synced base before editing.

4. **Concept review (plan pass): `cause: LifeChangeCause` replaces `lifelink` + `from_damage`.**
   - *Why:* one field for why a life total changes; the two flags allowed a lifelink-and-damage member no rule produces. Wire is unchanged apart from `from_damage: true` on damage members.
   - *Reversibility:* `pub(crate)` type; local to `proposed_event.rs` and its pattern sites.

5. **Irreversible once shipped, not blocking: the policy token `ReplacementEffect::DamageLifeFloor`.**
   - It enters `record_vocabulary` with this change and cannot be renamed on the patch line. It is the name a real `ReplacementEffect` variant would take if `Modification::DamageLifeFloor` migrates at `0.5.0`, so it is forward-compatible.

6. **For a person at the `0.5.0` cut: remove the `LIFE_LOSS_REPLACEMENTS` gate?**
   - Keeping it (choice 2) means trigger counts for `LosesLife` cards on two simultaneous hits differ between routed and unrouted boards. Removing it is one line plus `scripts/pinned_pilot.py record` and `scripts/engine_budget.py record`.

7. Real Angel's Grace dropped its source object at resolution. Retain the exact object in player floor records, focus the affected player for continuous floor offers, and project end-of-turn floors back to their original definition and timestamp in the v61 hash. Test the projection against the identical record without source_object.
8. The first optimized debug prebuild exceeded the timed command limit. Use CARGO_PROFILE_TEST_OPT_LEVEL=0 CARGO_PROFILE_TEST_DEBUG=0 on mini-heart for focused tests, prebuild with --no-run, then time-bound execution. The global Cargo config enables sccache.
9. Pass 2 uses cold GameSnapshot JSON for both orders of the catalog pair. Bloodletter is the only printed ModifyLifeLoss, and replay interventions cannot edit a definition. The +1 modifier is a scenario-local Gray Ogre ability, so both branches replay semantic commands against an exact clone and compare the unobserved fork digest. Keep that driver out of the catalog.
10. PaymentProfileBuilder::add_effect only handled Modification::Replacement, leaving a resolved Angel's Grace out of the board arithmetic profile. Route DamageLifeFloor through the same classification as the printed effect and check both forms.

11. Compress keeps the v61 lifelink_proposed wire name while naming the Rust field damage_consequences_proposed. Protection alone retains its damage-source fallback.
