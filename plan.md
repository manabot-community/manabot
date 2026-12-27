# Plan: bff300 — BLB 6 (Bloomburrow creatures part 3 of 4, 33 cards)

## Operational Constraints (Carry Across Every Pass)

- **Host & build locks:** Use `mini-heart`, `sccache`, and one shared native build slot. For every native build, measurement, test, and extension rebuild, run in the foreground prefixed with:
  ```sh
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1
  ```
  Acquire ONLY those two lock paths in that exact order (reversing deadlocks concurrent checkouts), and release both locks between commands.
- **Bounded execution on macOS (no GNU `timeout`):** For bounded native tests and seeded QA, place `perl -e 'alarm 290; exec @ARGV' --` *after* both `lockf` commands and `env CARGO_BUILD_JOBS=1`, immediately before the test binary. Pre-build with `cargo test --no-run` under the same locks if compilation needs a separate step. Combine focused filters that share a test binary into one bounded command and record matched checks.
- **Python & Scryfall:** Run Python via `uv run` (or `uv run --no-sync` / `uv run --no-project` where applicable). Local verified Default Cards snapshot:
  `"/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"` (quote the path for `scripts/cards/refresh_printings.py` and `scripts/refresh_card_fixture.py`). Rebuild this checkout's extension under the locks before running `refresh_printings.py`, `coverage.py`, or `judge_qa_census.py check`.
- **Compatibility & hygiene:** Preserve 0.4.x compatibility, both `card_frames` settings of the single graph policy input, exact legal offers, hidden information, replay, and unaffected digests. Run `cargo fmt --manifest-path managym/Cargo.toml --all -- --check` after the last Rust edit before each push; run `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features` when touching cross-crate or `managym/src/` code. Leave `.lf/wave/coverage/review.jsonl` untouched on admission. No additional Work or workspaces.
- **Host baseline check (2026-12-26):** 277 GiB free on `/System/Volumes/Data`; ~49.7k free pages + 348.8k inactive pages (16 KiB pages).

## Cohort Reconciliation (`main` @ `c2478ed91`)

- **Assigned:** 33 Standard-legal paper Oracle IDs in `.lf/scratch/batch.tsv`.
- **Already admitted on `main`:** 0 of 33 (none present in `managym/cards/src/printings/*.tsv` or `managym/cards/data/*.json`).
- **First-printing sets:**
  - **32 cards in `blb`** -> `managym/cards/data/blb.json`, `managym/cards/tests/cards/blb.rs` (test root: `a_c`).
  - **1 reprint in `dmu`**: **Serra Redeemer** (`39bb051f-1ca7-4d9b-b33b-7f559f816e3e`, first paper printing `dmu #282` `a8b9cb5c-29f2-46ed-803e-c2170955217c`, reprinted in `blb #387`) -> `managym/cards/data/dmu.json`, `managym/cards/tests/cards/dmu.rs` (test root: `d_g`).
- **Blocked / cross-engine refactors:** None (0 blocked). All 33 cards compose on existing rules types (`PlayPermission`, `PlayTerms`, `AddManaCombination`, `TriggerCondition::{Expend, BecomesTargeted, OnceEachTurn, While, AnyOf, InGraveyard}`, `AdditionalCost::Offspring`, `Effect::{SelectCards, Move, CreateDelayedTrigger, GrantPlay}`, `TriggerSubject::ThisOr`, `Restriction::CantBeBlockedBy`, `CounterKind::{Finality, Flying, Stun}`), with one local payment/affordability/labeling fix in `managym/src/flow/{play,payment,action}.rs` for **Osteomancer Adept**'s `Forage` additional cost on granted graveyard casts.
- **Limited closure:** Not applicable — this Task is Bloomburrow creatures part 3 of 4 (partial BLB batch); BLB is not closing here (`CLOSED_LIMITED_SETS` / collation / trophy corpus untouched).

## Shared mechanisms

### Forage as a granted spell additional cost (`PlayTerms::additional_costs` + `PaymentCost::Forage`, unlocking `Osteomancer Adept`)

- **CR rule & noun:** CR 701.61a (*forage*: exile three cards from your graveyard or sacrifice a Food), CR 601.2a (spell moves to the stack before costs are paid, so it cannot exile itself), CR 601.2f & CR 601.2h (total cost determination and payment of multiple simultaneous additional costs without double-spending one resource), CR 122.1h (*finality counter* replacement effect on entering from a cast), CR 305.9 (a land creature such as Dryad Arbor can only be played as a land, never cast as a spell).
- **External precedent:**
  - **Forge** (`forge-gui/res/cardsfolder/o/osteomancer_adept.txt`): `Mode$ Continuous | Affected$ Creature.nonLand+YouOwn | MayPlay$ True | AffectedZone$ Graveyard | RaiseCost$ Forage` paired with a separate command-zone `SpellCast` trigger that creates a one-shot `Moved` replacement effect adding a `FINALITY` counter. Works, but splits casting permission and entry counter across a second command-zone object.
  - **XMage** (`Mage.Sets/src/mage/cards/o/OsteomancerAdept.java`, issue `#16829`): `AsThoughEffectType.CAST_FROM_NOT_OWN_HAND_ZONE` + `OsteomancerAdeptWatcher` + `ForageCost`. XMage issue `#16829` specifically hit the pre-cast legality trap (*"Osteomancer Adept marks graveyard creatures as playable when you can't forage"*).
  - **Phase** (`crates/engine/src/game/casting.rs`, `payment_transaction.rs`, issue `#10393`): graveyard permission pool (`graveyard_permission_sources` / `GraveyardAuthorityResolution`), where issue `#10393` hit dropped forage costs on temporary graveyard cast grants.
- **Single owner in managym:**
  - **Definition:** `Effect::ApplyContinuous` on `ObjectSelector::Players(PlayerSelector::You)` with `Modification::GrantStatic(StaticAbility::PlayPermission(StaticPlay { from: PlayScope::Zone { zone: ZoneType::Graveyard, owner: Actor::You }, who: Actor::You, terms: PlayTerms { predicate: CardPredicate::card_type(CardType::Creature), additional_costs: vec![PaymentCost::Forage], enters_with: Some(CounterKind::Finality), .. } }))` for `EffectDuration::EndOfTurn`. Zero new AST variants, zero new state fields, zero schema or state-hash changes.
  - **Local flow fix (`managym/src/flow/{play,payment,action}.rs`):** Previously, `PaymentCost::Forage` only appeared on spells where Forage was the sole non-mana additional cost (`Feed the Cycle`). Under `Osteomancer Adept`, any graveyard creature spell can combine `CostComponent::Forage` with its own printed additional cost (`Sacrifice`, `ReturnToHand`, `Discard`, `ExileFromGraveyard`):
    1. `play.rs::can_pay_priced_spell`: currently branches `if let Some(...) = sacrifice { ... } else if extra.any(Forage) { ... }`, skipping Forage affordability whenever a spell also has a `Sacrifice`/`ReturnToHand` cost (falsely offering unpayable casts and deadlocking during payment, or allowing one Food to satisfy both costs). Also omits `has_forage` from the `discarded` count, falsely rejecting a cast with 2 graveyard cards + 1 mandatory discard card. Fix: evaluate Forage (both exile-3 path accounting for `graveyard` exile costs + `discarded` cards, and Food-sacrifice path accounting for disjoint permanent sacrifices) jointly alongside `sacrifice`/`graveyard`/`discard` without dropping either check. Fast path stays O(1) when `!has_forage` (zero overhead on non-forage spells).
    2. `payment.rs::forage_objects`: when `payment.owed` contains `Forage` alongside another `Sacrifice` or `ExileFromGraveyard` component, verify the exile-3 path leaves enough graveyard cards for remaining graveyard-exile costs and the Food-sacrifice path preserves remaining sacrifice/mana obligations (no double-spending a single Food across two sacrifice costs, per WotC ruling).
    3. `action.rs` graveyard route description: render `PlayScope::Zone { zone: ZoneType::Graveyard }` with `PaymentCost::Forage` in `additional_costs` as `"from graveyard by foraging"` so offers remain distinguishable when combined with another graveyard permission (e.g., `Yawgmoth's Will` or `Leonardo, Sewer Samurai`).
- **Consumer projection:**
  - `Observation`: already projects the temporary player `ContinuousEffect` (`GrantStatic(PlayPermission)`) and cast `Action` offers; finality counters project through existing `CounterKind::Finality`. No column or schema changes.
  - `PolicyInput` (both `card_frames` settings): `CostComponent::Forage` already maps in `policy_input/choices.rs` (`PaymentCost::Forage`); no token or embedding changes; `test_pinned_pilot.py` stays at zero drift.
  - `text_observation` & `Academy`: route description renders `"from graveyard by foraging"` on the cast offer without altering existing `"from graveyard"` / `"with granted flashback"` labels.
  - `known_decklist`: not applicable (graveyard and battlefield are public zones).
- **Rust test scenarios to reproduce:**
  - Cast creature from graveyard by sacrificing a Food -> enters with a finality counter; dying exiles it instead, while bouncing to hand moves it to hand normally; losing abilities still exiles on death.
  - Cast creature from graveyard by exiling 3 *other* graveyard cards; with only 3 cards total including the creature itself (2 other cards) and no Food, cast is NOT offered (XMage `#16829`, CR 601.2a).
  - Timing rules still enforced (non-flash creature cannot be cast at instant speed; flash creature can); `Dryad Arbor` in graveyard cannot be cast (CR 305.9).
  - Multiple finality counters are redundant; activating Osteomancer Adept twice still works cleanly and doesn't require double-foraging.
  - Combined additional costs: casting `Rottenmouth Viper` (sacrificing 1 nonland permanent) or a creature with mandatory sacrifice via Osteomancer Adept with only 1 Food and 0 other graveyard cards is refused (cannot sacrifice the same Food for both costs); with 1 Food + 1 other nonland permanent (or 3 other graveyard cards + 1 nonland permanent), both costs are paid cleanly.
  - Works even if Osteomancer Adept leaves the battlefield after its activated ability resolves; expires at end of turn.

*(All other 32 cards reuse existing shared mechanisms without engine changes; their non-trivial XMage/Forge scenarios are listed in each slice below.)*

## Slices

### `slice-1` — DONE (see git log, 'Add 16 Bloomburrow and Serra Redeemer creatures'; printings/fixtures refresh deferred to slice-3; note: prowess is a Casts trigger not a keyword, 'another' on a TargetClause requirement not spec, mana order {1}{W}{R}) — 16 composing cards: Evergreen, Valiant, Bird/Frog ETB & combat, Mentor statics (15 `blb` + 1 `dmu`)

- **Cards (16):**
  - `blb` (`managym/cards/data/blb.json`, `managym/cards/tests/cards/blb.rs`, test root `a_c`):
    1. `blb.moonrise_cleric` (Moonrise Cleric — hybrid `{1}{W/B}{W/B}`, Flying, attack gain 1)
    2. `blb.mouse_trapper` (Mouse Trapper — Flash, Valiant tap opponent's creature)
    3. `blb.nettle_guard` (Nettle Guard — Valiant +0/+2 EOT; `{1}`, Sac: destroy target artifact or enchantment)
    4. `blb.pileated_provisioner` (Pileated Provisioner — Flying, ETB +1/+1 counter on target creature you control without flying)
    5. `blb.plumecreed_escort` (Plumecreed Escort — Flash, Flying, ETB target creature you control gains hexproof EOT)
    6. `blb.plumecreed_mentor` (Plumecreed Mentor — Flying, `ThisOr(other creature you control with flying)` ETB -> +1/+1 counter on target creature you control without flying)
    7. `blb.pond_prophet` (Pond Prophet — hybrid `{G/U}{G/U}`, ETB draw 1)
    8. `blb.quaketusk_boar` (Quaketusk Boar — Reach, Trample, Haste)
    9. `blb.raccoon_rallier` (Raccoon Rallier — `{T}` sorcery-only: target creature you control gains haste EOT)
    10. `blb.ravine_raider` (Ravine Raider — Menace; `{1}{B}`: +1/+1 EOT)
    11. `blb.seedglaive_mentor` (Seedglaive Mentor — Vigilance, Haste, Valiant +1/+1 counter on self)
    12. `blb.seedpod_squire` (Seedpod Squire — hybrid `{3}{W/U}`, Flying, attack target creature you control without flying +1/+1 EOT)
    13. `blb.shrike_force` (Shrike Force — Flying, Double Strike, Vigilance)
    14. `blb.stickytongue_sentinel` (Stickytongue Sentinel — Reach, ETB return up to one other target permanent you control to owner's hand)
    15. `blb.stormcatch_mentor` (Stormcatch Mentor — Haste, Prowess, instant/sorcery spells you cast cost `{1}` less)
  - `dmu` (`managym/cards/data/dmu.json`, `managym/cards/tests/cards/dmu.rs`, test root `d_g`):
    16. `dmu.serra_redeemer` (Serra Redeemer — Flying, whenever another creature you control with power 2 or less enters, put two +1/+1 counters on it)
- **Key non-trivial / external scenarios to test:**
  - **Valiant (`Mouse Trapper`, `Nettle Guard`, `Seedglaive Mentor`):** resolves before the targeting spell/ability; triggers only once per turn (2nd own target does not trigger; opponent targeting does not trigger); retargeted own spell triggers; copied own spell targeting it triggers; new turn resets.
  - **Serra Redeemer (Forge `serra_redeemer.txt`, WotC ruling):** checks power <= 2 ONLY at entry (includes entry counters and anthems — a 2/2 entering with a +1/+1 counter enters as 3/3 and does NOT trigger; a 2/2 pumped to 4/4 in response to the trigger STILL gets two +1/+1 counters); does not trigger on self.
  - **Plumecreed Mentor:** triggers on self even if entering without flying (`ThisOr`), triggers on another flying creature you control entering, does NOT trigger on opponent's flyer or non-flyer; cannot target a creature with flying.
  - **Stormcatch Mentor:** reduces only generic mana of instants/sorceries (never colored pips, never creatures/artifacts); applies after cost increases (kicker/offspring/additional) and alternative costs (flashback); mana value unchanged.
  - **Stickytongue Sentinel:** `up to one` allows 0 targets; cannot target self (`another: true`); can target non-creature permanent (land/enchantment) you control.
- **Deleted symbols:** None.
- **Focused checks:**
  ```sh
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 \
    cargo test --manifest-path managym/Cargo.toml --no-run -p managym-cards --test a_c --test d_g --test catalog
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 \
    perl -e 'alarm 290; exec @ARGV' -- cargo test --manifest-path managym/Cargo.toml -p managym-cards --test a_c blb:: -- --test-threads 2
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 \
    perl -e 'alarm 290; exec @ARGV' -- cargo test --manifest-path managym/Cargo.toml -p managym-cards --test d_g dmu::serra_redeemer -- --test-threads 2
  ```

### `slice-2` — DONE in 94c8bcbfd (16 blb cards, 18 tests in `creatures_part_3_more`; catalog 67 pass). Not yet witnessed (strengthen in slice-3 if budget): Persistent Marshstalker's graveyard return-attacking path (only static +1/+0 tested), Moonstone Harbinger life-loss branch, Star Charter/Soothsayer net-zero, Nightwhorl/Rampager CR 509.1b timing, Muerra first-main mana/Expend 8 GrantPlay, Mistbreath bounce-token, Salvation Swan token/aura rulings. Notes: clause uses `source_relation: Other` (not `another`); Starseer punisher = nested SelectCards + May + If Not Moved; new delayed-trigger names added to V11_DELAYED_CODES in definitions.rs; fixture trap: force_permanent_on_battlefield takes the hand copy first.

### `slice-3` — PASS A DONE (dd37a2800 card+forage fix, d3c19decc printings/fixtures; extension rebuilt; refresh_printings, refresh_card_fixture, judge_qa_census check, coverage --batch report all clean, catalog 67 pass, 5 `osteomancer_adept` tests pass). `play.rs::can_pay_priced_spell` now composes forage with own sacrifice/return (union candidates, count owed+1) and counts discards toward forage-by-exile. action.rs "from graveyard by foraging" label NOT done (optional; check action.rs route description). Revert `cn2.tsv` drift if refresh reruns (snapshot-driven, unrelated).
- **PASS B DONE (520bf4931):** ledger rows closed (blb.jsonl, blb.none.txt, dmu.jsonl), `rulings_census --set blb --set dmu` clean, `oracle_rulings_ledger_is_valid` passes, 7 `blb::ruling_witnesses` tests pass (Marshstalker defender choice has only one defender in the witness; Hellrider didn't ping for Hermit in that fixture so 8ea4 reuses brimaz witness). **REMAINING (pass C):** clippy workspace, observability, conformance_tests, printings lib test, `mechanic_rulings`/`cr_citations`, pytest handoff list (section 5 above). Old pass-B list for reference: (1) Oracle rulings ledger: `rules_tests oracle_rulings_ledger_is_valid` fails listing 33 unaudited cards; run with `cargo test -p managym --features fixtures,managym-test-support/fixtures --test rules_tests oracle_rulings` from managym/ (under locks, alarm 280; the first compile exceeds 290s so pre-build with --no-run in background). Fill `managym/tests/fixtures/oracle_rulings/blb.jsonl`, `blb.none.txt`, `dmu.jsonl` per the ruling section below, with witnesses. (2) strengthen unwitnessed slice-2 paths (Marshstalker return-attacking, Muerra first-main/Expend 8, Rampager/Hermit 509.1b). (3) clippy workspace, observability test, conformance, pytest handoff list below, `scripts/rulings_census.py --set blb --set dmu`.

(older slice-3 spec follows)
### `slice-3` — Local Forage + additional-cost composition fix, `Osteomancer Adept`, and final card-batch handoff checks

- **Engine edits (`managym/src/flow/{play,payment,action}.rs`):**
  - Fix `can_pay_priced_spell` and `forage_objects` so `CostComponent::Forage` composes accurately with other spell additional costs (`Sacrifice`, `ReturnToHand`, `Discard`, `ExileFromGraveyard`) with zero overhead when `!has_forage`.
  - Distinguish `"from graveyard by foraging"` in `action.rs` route descriptions.
- **Card (1):** `blb.osteomancer_adept` (`managym/cards/data/blb.json`, `managym/cards/tests/cards/blb.rs`, test root `a_c`) with directed tests covering all 10 testable WotC rulings (including `Dryad Arbor`, finality counter behavior under ability loss and non-graveyard moves, Food vs 3-card exile, cannot exile self, cannot double-spend a Food across two costs, timing restrictions, and post-departure persistence).
- **Deleted symbols:** None.
- **Card-batch handoff checks (run on this final slice after rebuilding the native extension under both locks):**
  1. Format & lint:
     - `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`
     - `/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features`
  2. Canonical catalog JSON format & rebuild extension:
     - `MANAGYM_CARDS_FORMAT=write` catalog test + `uv run python scripts/build_managym_extension.py` (under both locks)
  3. Refresh printings & Scryfall snapshot (from local snapshot):
     - `uv run python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
     - `uv run python scripts/refresh_card_fixture.py --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
  4. Native handoff checks (each bounded with `perl -e 'alarm 290; exec @ARGV' --` under both locks):
     - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test a_c blb:: -- --test-threads 2`
     - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test d_g dmu:: -- --test-threads 2`
     - `cargo test --manifest-path managym/Cargo.toml -p managym --test conformance_tests -- --test-threads 2`
     - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --lib printings:: -- --test-threads 2`
     - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test catalog -- --test-threads 2`
     - `cargo test --manifest-path managym/Cargo.toml -p managym-cards --test observability -- --test-threads 2`
     - `cargo test --manifest-path managym/Cargo.toml -p managym --test rules_tests oracle_rulings -- --test-threads 2`
     - `cargo test --manifest-path managym/Cargo.toml -p managym --test rules_tests mechanic_rulings -- --nocapture --test-threads 2`
     - `cargo test --manifest-path managym/Cargo.toml -p managym --test rules_tests cr_citations -- --test-threads 2`
     - `cargo test --manifest-path managym/Cargo.toml -p managym-engine --lib state_edit -- --test-threads 2`
  5. Python handoff checks (from repo root):
     - `uv run --extra dev python -m pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q`
     - `uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv`
     - `uv run --no-project python scripts/rulings_census.py --set blb --set dmu` (close all rulings in `oracle_rulings/blb.jsonl`, `oracle_rulings/blb.none.txt`, `oracle_rulings/dmu.jsonl`)
     - `uv run --no-sync python scripts/judge_qa_census.py check`
     - `uv run --extra dev python -m pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q`
     - `uv run --extra dev python -m pytest tests/model/test_input_readings.py tests/model/test_effect_vocabulary.py tests/model/test_admission.py tests/model/test_pinned_pilot.py -q`

## Authoritative Oracle Rulings (Scryfall WotC Audit)

All 33 assigned cards audited from Scryfall `/cards/<id>/rulings` (`source == "wotc"`): **77 total ruling rows across 21 cards, 12 cards with 0 rulings**.

- **Zero rulings (12 cards -> `oracle_rulings/blb.none.txt`):**
  `blb.moonrise_cleric`, `blb.moonstone_harbinger`, `blb.pileated_provisioner`, `blb.plumecreed_escort`, `blb.plumecreed_mentor`, `blb.pond_prophet`, `blb.quaketusk_boar`, `blb.raccoon_rallier`, `blb.ravine_raider`, `blb.seedpod_squire`, `blb.shrike_force`, `blb.stickytongue_sentinel`.
- **Rulings to close in `oracle_rulings/blb.jsonl` (76 rows across 20 BLB cards) & `oracle_rulings/dmu.jsonl` (1 row for `dmu.serra_redeemer`):**
  - `blb.mistbreath_elder` (1): mandatory bounce of another creature if present, else optional self-bounce -> `tested`.
  - `blb.mouse_trapper` (3), `blb.nettle_guard` (3), `blb.seedglaive_mentor` (3): Valiant resolves before targeting spell/ability; retarget triggers; spell copy targeting triggers -> `tested` (reuse shared summaries from `blb.jsonl`, card-specific or verified Valiant witnesses).
  - `blb.muerra_trash_tactician` (7): timing/costs for exiled cards; persists after Muerra leaves; expend once-per-turn crossing; expend counts actual mana spent; sees prior spells same turn; first main ability is not a mana ability (uses stack); any `{R}`/`{G}` combination -> all 7 `tested`.
  - `blb.nightwhorl_hermit` (1): reaching Threshold after blocked doesn't make it unblocked -> `tested`.
  - `blb.osteomancer_adept` (11): Food is artifact type not creature type (`tested`); Food cannot pay multiple costs (`tested`); "don't eat the delicious cards" (`out-of-scope`, `reason: "informational note"`); finality counters allow non-graveyard moves (`tested`); finality counters aren't keyword counters and work under ability loss (`tested`); timing rules still apply (`tested`); can't forage without 3 GY cards or Food (`tested`); opponents can't respond mid-cast to remove GY/Food (`tested`); multiple finality counters redundant (`tested`); `Dryad Arbor` cannot be cast (`tested`, `fut.dryad_arbor` is in catalog); finality counters work on any permanent (`tested`).
  - `blb.persistent_marshstalker` (2): chooses defender independently of other Rats; enters attacking without triggering attack triggers -> both `tested`.
  - `blb.reptilian_recruiter` (1): targets any creature, checks power <= 2 or another Lizard at resolution -> `tested`.
  - `blb.roughshod_duo` (3): Expend crossing/once-per-turn, actual mana spent, prior mana same turn -> all 3 `tested`.
  - `blb.rust_shield_rampager` (10), `blb.splash_lasher` (9), `blb.steampath_charger` (9): 9 shared Offspring rulings each (8 `tested`, plus `610998937818` self-reference clarity note `out-of-scope` / `"informational note"` matching `blb.manifold_mouse` / `blb.iridescent_vinelasher`), plus Rust-Shield Rampager's post-block power reduction ruling (`tested`).
  - `blb.salvation_swan` (2) & `blb.skyskipper_duo` (2): returned permanent is a new object (Auras to GY, Equipment detaches, counters gone); exiled token ceases to exist and does not return -> all `tested`.
  - `blb.seasoned_warrenguard` (1): controlling a token checked only on attack declaration, not resolution -> `tested`.
  - `dmu.serra_redeemer` (1): power <= 2 checked only on entry (including entry counters), not resolution -> `tested`.
  - `blb.star_charter` (2), `blb.starlit_soothsayer` (2), `blb.starseer_mentor` (2): net-zero gain+loss still triggers; end-step life change doesn't trigger; Starseer Mentor opponent may always choose to lose 3 life even when able to discard/sacrifice -> all `tested`.
  - `blb.stormcatch_mentor` (2): reduces only generic mana; applies after cost increases/alternatives and doesn't change mana value -> both `tested`.

## Stress shapes

Boards to benchmark in `card-perf` across sizes `N = 4, 8, 16`:

1. **Osteomancer Adept + wide graveyard + Foods (`blb.osteomancer_adept`)**
   - **Cards:** `Osteomancer Adept` (activated this turn), `N` distinct creature cards in your graveyard (mix of plain creatures and creatures with optional sacrifice additional costs such as `Rottenmouth Viper`), `N` Food tokens, sufficient mana.
   - **Step:** Priority legal-action enumeration (`opening_actions` / `can_pay_priced_spell`) and Forage payment (`forage_objects`).
   - **Growth axis:** `N` graveyard creatures x `N` Foods — verifies `Forage` affordability and payment checks stay linear in graveyard/Food count and short-circuit cleanly on non-forage boards.
2. **Muerra, Trash Tactician + wide Raccoon board (`blb.muerra_trash_tactician`)**
   - **Cards:** `Muerra, Trash Tactician` + `N - 1` other Raccoons (`Raccoon Rallier`, `Roughshod Duo`, `Rust-Shield Rampager`).
   - **Step:** First main phase trigger resolution (`AddManaCombination` / `ManaSplit`) + spell cast Expend check.
   - **Growth axis:** `N` Raccoons producing `N` sequential `{R}`/`{G}` choices (verifies monotone `ManaSplit` stays `O(N)` choices per step without `2^N` blowup).
3. **Plumecreed Mentor / Salvation Swan + wide non-flying board (`blb.plumecreed_mentor`, `blb.salvation_swan`)**
   - **Cards:** `N` copies of `Plumecreed Mentor` (or `Salvation Swan`), `N` non-flying creatures you control, casting another Bird/flyer.
   - **Step:** `EntersTheBattlefield` trigger fanout (`ThisOr`) + target enumeration (`without_keyword: Flying`, `up to one`).
   - **Growth axis:** `N` triggers x `N` non-flying legal targets.
4. **Persistent Marshstalker + wide Rat board & graveyard (`blb.persistent_marshstalker`)**
   - **Cards:** `N` Rats on battlefield + `4` `Persistent Marshstalker` in graveyard (with Threshold >= 7) + mana to pay `{2}{B}`.
   - **Step:** Layer evaluation (`+1/+0` per other Rat) and declare-attackers graveyard trigger matching (`InGraveyard` `Attacks(Rat, Batch)`).
   - **Growth axis:** `N` attacking Rats x layer statics + graveyard trigger scan.
5. **Offspring + death fanout (`blb.steampath_charger`, `blb.rust_shield_rampager`, `blb.splash_lasher`)**
   - **Cards:** `N` copies of `Steampath Charger` (half original, half 1/1 Offspring tokens) + board wipe / priority enumeration.
   - **Step:** Layer evaluation of `CreateTokenCopy` (`SetBasePt(1, 1)`) + simultaneous `Dies` trigger fanout.
   - **Growth axis:** `N` copies on battlefield.

## Handoff Record

- `card-batch` plan written at base `c2478ed91` (2026-12-26).
- `card-review` pass 1 at `520bf4931` (2026-12-26): **iterate** — 6 review targets filed.
- `card-review` pass 2 at `2e1921012` (2026-12-26, post-`origin/main` merge `3ff111fc3`): **iterate** — 4 review targets filed.
- `card-review` pass 3 at `ab4545216` (2026-12-26): **iterate** — Pass 2 Targets 2 (`action.rs` `PlayScope::Zone(Graveyard)` `"from graveyard by foraging"` label + assertion) and 3 (`blb.jsonl` witnesses `6bedff282313` and `ac988901aa96` + `creature_spells_keep_their_timing_during_combat`) are **met**; Target 1 landed `mana.rs::forage_survives_sacrifice` + `the_creature_sacrifice_leaves_a_food_for_the_forage`, leaving 1 Standard-legal deadlock (`play.rs:2816` missing `|| graveyard.is_some()` for `dsk.abhorrent_oculus` + `blb.osteomancer_adept`) and 2 small composition edges (`mana.rs:7847` `How::Returned` handling; `play.rs:2878-2889` Food departure reservation). Verified passing at `ab4545216`: `cargo fmt --check`, `cargo clippy --workspace --all-targets --all-features` (`PYO3_PYTHON="$PWD/.venv/bin/python"`, 0 new warnings in touched hunks), `a_c blb::` (342), `d_g dmu::serra_redeemer`, `conformance_tests`, `managym-cards --lib printings::` (4/4), `catalog`, `observability`, `rules_tests --features fixtures,managym-test-support/fixtures -- oracle_rulings mechanic_rulings cr_citations` (6/6), extension rebuild, `coverage.py report --batch .lf/scratch/batch.tsv` (33/33 ready, 0 blocked), `rulings_census.py --set blb --set dmu` (0 missing, 0 stale), `judge_qa_census.py check` (0 missing, 0 stale), `public_api.py check`, and Python handoff pytest (349 passed). Only `managym-engine --lib state_edit` timed out during cold unit-test compile at 290s (needs `--no-run` pre-build first). See `.lf/scratch/concept-review.html`.
- `card-review` pass 4 at `455d93185` (2026-12-26, merged over `origin/main` `86bc34613`): **iterate** — Pass 3 Target 1 fixed all three code items in `play.rs:2734,2816,2878-2889` and `mana.rs:7841-7866`, and Pass 10 + Pass 4 verified all native and Python checks on `455d93185` (`state_edit` 29, clippy, conformance 6, `rules_tests` 6, `cargo fmt --check`, extension rebuild, `coverage.py report --batch .lf/scratch/batch.tsv` 33/33 ready / 0 blocked, `rulings_census.py --set blb --set dmu` 0 missing / 0 stale, `judge_qa_census.py check` 0 missing / 0 stale, `public_api.py check`, and Python handoff pytest 98 + 20 = 118 passed; `test_effect_vocabulary.py` was removed on `main`). However, `abhorrent_oculus_exile_and_forage_never_count_a_graveyard_card_twice` only checked `can_cast` and never cast/paid `Abhorrent Oculus`, leaving a Standard-legal mid-payment deadlock in `payment.rs:2963` (`forage_objects` calls `can_pay_with_mana_abilities(player, payment.mana().0, None)`, ignoring trailing `ExileFromGraveyard`/`CollectEvidence` and mana help `Delve`/`Convoke`/`Improvise`/`Waterbend` — deadlocking `Abhorrent Oculus` with 6 GY + 1 Food and `Teval, Arbiter of Virtue` / Standard Convoke creatures). See `.lf/scratch/concept-review.html`.
- `card-review` pass 5 at `22a14c8cf` (2026-12-26, commits `cfe4b6831` + `22a14c8cf` over base `86bc34613`): **advance** — `cfe4b6831` resolved the Pass 4 `payment.rs:2963` deadlock by adding `forage_cards_leave_payable` (preserving the O(1) fast path when `!graveyard_cost && payment_help.is_empty()`, and checking `graveyard_shortfall` + `fork.modeled_payment_possible` on a fork without the foraged graveyard cards otherwise) and extended `blb::osteomancer_adept::abhorrent_oculus_exile_and_forage_never_count_a_graveyard_card_twice` to cast, pay with Food, exile 6, pay mana, settle, and assert `CounterKind::Finality == 1`; `22a14c8cf` added `blb::teval_delve_composes_with_convoke`. Re-verified in Pass 5 on `22a14c8cf`: `cargo fmt --check`, `PYO3_PYTHON="$PWD/.venv/bin/python" cargo clippy --workspace --all-targets --all-features` (0 errors, 0 new warnings in touched hunks), `a_c -- osteomancer_adept teval_delve_composes_with_convoke feed_the_cycle` (13/13), `conformance_tests` (6/6), `rules_tests --features fixtures,managym-test-support/fixtures -- oracle_rulings mechanic_rulings cr_citations` (6/6), `managym-engine --lib -- state_edit forage graveyard_shortfall` (32/32), extension rebuild (`scripts/build_managym_extension.py`), `coverage.py report --batch .lf/scratch/batch.tsv` (33/33 ready, 0 blocked), `rulings_census.py --set blb --set dmu` (0 missing, 0 stale), `judge_qa_census.py check` (0 missing, 0 stale), `public_api.py check`, and Python handoff pytest (`test_check_scryfall`, `test_card_coverage_audit`, `test_input_readings`, `test_admission`, `test_pinned_pilot`: 98 passed; `test_text_observation -k "label or every_observed_field"`: 20 passed). Residual test-depth and 3-way combo edge cases recorded under `## Deferred findings` for `ship-review`. See `.lf/scratch/concept-review.html`.

## Review targets

All review targets met at `22a14c8cf` (`advance`).

## Deferred findings

- Re-verify the `.lf/scratch/questions.md` note about `Hellrider` not pinging in a fixture once `persistent_marshstalker`'s multi-defender witness lands, and clear `questions.md` if it was just a fixture setup issue (CR 508.4 ruling `8ea4e5844a9f` is already witnessed by `bng::brimaz::the_attacking_cat_soldier_does_not_trigger_attack_abilities`).
- `forage_by_exile_payable` probes `&graveyard[..from_graveyard]` when forking; preferring non-matching cards before matching cards when `graveyard` has a predicate filter (e.g., non-Standard `vow.cobbled_lancer` with 1 creature + 3 lands) would avoid a false negative on predicate-filtered `ExileFromGraveyard + Forage` spells.
- `forage_cards_leave_payable` (`managym/src/flow/payment.rs:2973-3015`) leaves `arrivals[..spent]` in Hand/Battlefield on `fork`, so a 3-way combo of Discard/Sacrifice arrival + `Teval` Delve + `Osteomancer Adept` Forage with exact mana and a Food could count a spent arrival toward `delve_arrivals` on `fork`; moving `arrivals[..spent]` to Exile on `fork` (and matching `ExileFromGraveyardCardTypes`/`ExileFromGraveyardSymbols` for non-Standard creatures) closes that edge case.
- Test depth notes for `blb::osteomancer_adept`: `abhorrent_oculus_exile_and_forage_never_count_a_graveyard_card_twice` casts/pays/settles the 6 GY + 1 Food branch (with `Finality == 1`) without explicitly asserting `!offered_cards(&s).contains(&bolt)` during Forage or casting the 9 GY + 0 Foods branch, and `22a14c8cf` witnessed `Teval` + Convoke (`teval_delve_composes_with_convoke`) rather than `Teval` + `Osteomancer Adept` Forage (`forage_cards_leave_payable` Delve path). Non-blocking on Pass 5 (`forage_cards_leave_payable` handles both paths via `fork.modeled_payment_possible`).


## Pass 6 result (implement)

- Review targets 1, 2, 3, 4 done (commits: forage arrivals + graveyard label; exact Food reservation + `one_food_never_pays_for_both...` test; Starseer Mentor OptionalPayment). Target 2(c) (Food + non-Food artifact sacrifice) and the `mana.rs::sacrifice_payment_choices` trailing-Forage guard were not needed by the directed tests; not separately built.
- Remaining for next pass: target 5 (witness/scenario gaps in blb.rs/dmu.rs), target 6 (Pass C native handoff checks; rerun catalog format, `coverage.py --batch`, rulings census, printings refresh since blb.json changed for Starseer Mentor).

## Pass 7 result (implement)

- Target 5 built: 7 witnesses (Marshstalker own-defender with planeswalker, Serra anthem + response-pump, Nightwhorl unblockable at Threshold only, Recruiter big creature with another Lizard, Rallier sorcery timing, Moonstone life-loss + opponent-turn, Mistbreath token). Ran green: `a_c` filters raccoon_rallier/nightwhorl/mistbreath/reptilian/moonstone/persistent_marshstalker (15 tests) and `d_g dmu::serra_redeemer` (3). `cargo fmt --all` also reformatted `src/flow/payment.rs`.
- Hellrider note in questions.md left unexplored (not needed by any witness).
- Remaining: target 6 — clippy, extension rebuild, full `a_c blb::`, `conformance_tests`, `printings::`, `catalog` format, `observability`, `rules_tests`, `state_edit`, plus Python checks (`coverage.py --batch`, `rulings_census.py`, `refresh_printings.py`, `judge_qa_census.py check`). Native lock is heavily contended by other checkouts; build with `--no-run` first, then run filters in one bounded call.

- `card-implement` pass 9: review targets 1-4 done (trailing-Forage guard `forage_survives_sacrifice` in mana.rs, Zone-graveyard "by foraging" label, Marshstalker/Adept ruling witnesses, blb.json canonical). blb:: 342, serra_redeemer, catalog, observability, conformance, extension rebuild, Python handoff 349 pass. Deferred: rules_tests (--all-features cc link fails locally), no state_edit target. play.rs edges not needed (directed test passes).
- pass 10: forage fixes verified (455d93185): state_edit 29, clippy, conformance 6, rules_tests ledgers 6, extension rebuild, coverage.py clean.

## Compress handoff at 2df3539a5

- Shared graveyard exile payment for forage, reused computed arrivals, passed reserved Food explicitly, and shared BLB board and stat helpers. No witness names or card data changed. The deferred payment combinations above remain outside this reduction.
- On mini-heart with sccache and the two locks above, passed BLB 344, Serra Redeemer 3, conformance 6, printings 4, catalog 66, observability 120, rules_tests (oracle_rulings, mechanic_rulings, cr_citations) 6, engine (state_edit, forage, graveyard_shortfall) 32. Engine compile hit the 285s alarm on first attempt. Separate --no-run prebuild and bounded retry passed.
- Extension rebuilt, both refresh scripts ran on default-cards-2026-12-18.jsonl.gz. Restored unrelated Palace Jailer sld printing dropped by snapshot and repeated printings, catalog and observability on the clean tree. Python Scryfall, coverage audit and input readings 93 passed, text observation 20 passed. Batch report passed, unrelated TRK trophy corpus absent. BLB/DMU rulings and judge QA censuses each had zero missing or stale rows. Diff against 86bc34613 has exactly 33 added definitions with matching printing IDs and fixture names, 77 ruling rows (73 tested, 4 out of scope), 12 zero-ruling cards. git diff --check passed.
