# MTGO Modern 3 — Card Batch Plan (`eb7a0a`)

22 Modern full-75 cards across 16 existing first-printing sets (`aer`, `avr`, `bok`, `chk`, `csp`, `eld`, `kld`, `mh2`, `mh3`, `mid`, `mrd`, `neo`, `nph`, `thb`, `usg`, `znr`).
Base commit audited: `d6939112e` (`origin/main`). All 22 Oracle IDs are currently absent from `managym/cards/src/printings/*.tsv`, `managym/cards/data/*.json`, and `.lf/wave/coverage/targets/*.tsv`. None requires a cross-engine refactor; 16 compose directly from shipped primitives, 1 unifies an existing ad-hoc field (`could_produce`), and 5 need compact local primitives.

## Review targets

Review pass 3 (against `31bff3633`): **advance** — no new concepts added since pass 2 (concept pass skipped; all cross-consumer checks re-verified after rebuilding `managym/_managym.cpython-313-darwin.so`):

- **Pass 2 target 1 (met):** `managym/cards/data/neo.json` canonicalized in `31bff3633`; `cargo test -p managym-cards --test catalog` passes 69/69 (including `data_format::data_files_are_canonical`).
- **Pass 2 target 2 (met):** `Effect::GrantPlay` in `managym/src/flow/resolution.rs` lazily allocates `CastPermissions::new_group` via `cast_permissions_mut()` on the first eligible granted object; `neo::march_of_reckless_joy_exiles_exactly_x_cards_at_instant_speed` asserts `cast_permissions.is_empty()` after `X = 0` (`n_r -- neo::march_of_reckless_joy` passes 8/8).
- **Cross-consumer & handoff verification (all pass on `31bff3633`):** `cargo fmt --all -- --check`, `ruff check`, `conformance_tests` (6/6), `printings::` (4/4), `catalog` (69/69), `observability` (124/124), `rules_tests` (`oracle_rulings` / `mechanic_rulings` / `cr_citations` 6/6), `managym-engine --lib` (`state_edit`, `record_vocabulary`, `effect_execution`, `policy_input` 312/312), `coverage.py report --batch .lf/scratch/batch.tsv` (22/22 ready, 0 blocked, 0 problems), `rulings_census.py` (0 missing rulings, 0 missing zero-ruling cards, 0 stale rows), `judge_qa_census.py check` (0 missing, 0 stale), `public_api.py check`, and 490/490 Python `pytest` (Scryfall, coverage audit, text observation, input readings, admission, pinned pilot, observation, game state edits, experience protocol, Academy drift gates, public API contract).
- **Deferred to CI:** Academy UI Svelte check (`npm --prefix academy/ui run check`, `svelte-kit` absent locally) and full `cargo clippy --workspace --all-targets --all-features`.

## Deferred findings

- **Unify `PlayTerms.one_of` / `group_limit` and `CastPermissionData.one_of` / `group_plays` at `0.5.0`:** Keeping `one_of: bool` alongside `group_limit` / `group_plays` is required on the `0.4.x` patch line to avoid breaking public API, `experience-v1.schema.json`, and frozen catalog/policy tokens. Collapse into one field in `0.5.0`.
- **Optional cleanup notes:** `tsp.living_end` and `tsp.greater_gargadon` in `managym/tests/fixtures/oracle_rulings/tsp.jsonl` share ruling hash `97e2df5967d7` and can be switched from `needs: ["targeted-suspend-card"]` to `tested` against `mh2::inevitable_betrayal_is_suspended_then_steals_a_creature_from_the_opponents_library`.
- **`usg.meltdown` `X = 0` witness:** `meltdown_destroys_artifacts_up_to_x` tests `X = 1`; an `X = 0` assertion (0-MV artifact/token) is optional polish.
- **Academy UI Svelte typecheck (`npm --prefix academy/ui run check`):** `svelte-kit` is absent from `academy/ui/node_modules` on `mini-heart`; deferred to CI (4-line additive diff in `types.ts` and `inspect.ts`).
- **Full `cargo clippy --workspace --all-targets --all-features`:** Run in CI or on the repaired diff to confirm zero new warnings in touched modules.

## Host & build rules (carry on every pass)

- **Host:** `mini-heart` (16 GiB RAM, 246 GiB free disk at audit), `sccache`, one shared native build slot.
- **Native build/test/extension lock command (strict lock order — never reverse; release between commands):**
  ```sh
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock \
    /usr/bin/lockf -k /tmp/manabot-native-build.lock \
    env CARGO_BUILD_JOBS=1 <cmd>
  ```
- **Bounded native test execution (<5 min, macOS lacks GNU `timeout`):** place `perl -e 'alarm 290; exec @ARGV' --` immediately after `env CARGO_BUILD_JOBS=1` and before the test binary. If compilation needs a separate call, pre-build with `cargo test --no-run` under the same locks first. Batch focused filters sharing one test binary into a single command and record matched checks.
- **Python & Scryfall snapshot:** use `uv run`. Use local snapshot `"/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"` (quoted) for `refresh_printings.py` and `refresh_card_fixture.py` (all 22 first printings and `token.angel_warrior_4_4_w_flying` are verified present in it). Rebuild this checkout's native extension before refreshing printings or running `judge_qa_census.py check`.
- **Pre-push gates:**
  - `cargo fmt --manifest-path managym/Cargo.toml --all -- --check` after the last Rust edit before each push.
  - Because slices 2–5 add variants/fields to cross-crate `managym-state` enums/structs, run `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features` under the locks before the first push.
  - Preserve `0.4.x` API compatibility, both `card_frames` settings of the single graph policy input, exact legal offers, hidden information, replay, and unaffected digests. Leave `.lf/wave/coverage/review.jsonl` untouched. No additional Work or workspaces.
  - Bounded fixtures and seeded QA only (timeout after lock acquisition, small seed groups per payment mode; a timeout is incomplete verification).

## Shared mechanisms

### 1. Unify `could_produce: Option<Color>` onto `CardPredicate` (Break the Ice + Obsidian Charmaw)

- **CR rule & noun:** CR 106.7 ("type of mana a permanent could produce"). Any type of mana an ability of a battlefield permanent would produce if it resolved now, accounting for replacement effects and ignoring whether activation costs (e.g. `{T}`) can currently be paid; off-battlefield objects return `false`.
- **Precedents:**
  - **Phase:** `crates/engine/src/game/could_produce.rs` (single CR 106.7 authority shared by `mana_sources.rs` and filters; evaluates layered abilities ignoring costs/tap state).
  - **Forge:** `forge-game/src/main/java/forge/game/card/CardProperty.java` (`canProduceManaColor Colorless`) used directly in `forge-gui/res/cardsfolder/b/break_the_ice.txt` (`ValidTgts$ Land.Snow,Land.canProduceManaColor Colorless`).
  - **XMage:** `Mage.Sets/src/mage/cards/b/BreakTheIce.java` (`BreakTheIcePredicate` checks `input.isSnow(game)` or `getActivatedManaAbilities(Zone.BATTLEFIELD)` containing `ManaType.COLORLESS`).
- **Single owner:** `CardPredicate` (`managym/state/src/predicate.rs`), stored as `PredicateNode::Has(Symbol::CouldProduce(Color))` inside `PredicateExtra` (keeps `size_of::<CardPredicate>() <= 64`, wire field `could_produce: Option<Color>`, rejecting `Color::Generic` in `authoring/rows.rs`). Delete the ad-hoc `could_produce: Option<Color>` field from `ObjectSelector::Each` (`managym/state/src/ability.rs`) and migrate `mh2.obsidian_charmaw` (`managym/cards/data/mh2.json`) to `CardPredicate.could_produce`.
- **Managym choice:** Evaluate through `PredicateTarget::could_produce` backed by the existing `Game::permanent_producible_mana_types_on(board, [id])` (already tested in `managym/src/flow/resolution_tests.rs:could_produce_counts_and_describes_only_battlefield_sources` and `manual_payment.rs:rockets_could_produce_all_colors_without_funding`). Add the appropriate `PredicateDomain` dependency bit(s) so layer/board invalidation stays exact when lands gain/lose mana abilities (e.g. Blood Moon / Urborg / ability removal). Composes naturally inside `any_of` (`[{"supertype": "snow"}, {"could_produce": "Colorless"}]`) for both `TargetSpec` (normal cast) and `ObjectSelector::Each` (Overload).
- **Consumer projection:** `CardPredicate` already projects through `ability_description` (add `could_produce` text phrase), `record_vocabulary`, `policy_input`, `Observation`, and `text_observation` via `Walk` / `Predicate` serialization. Check `tests/model/test_effect_vocabulary.py` and `observability.rs`.
- **Rust test scenarios:**
  - Normal cast destroys a Snow Forest (`supertype: snow`), a Wastes / tapped Eldrazi Temple / tapped Urza's Tower (`could_produce: Colorless`, even while tapped — CR 106.7, ruling 6), and rejects a non-snow Mountain / Forest that only produces colored mana.
  - Overloaded cast (`{4}{B}{B}`) destroys all snow and `{C}`-producing lands simultaneously with zero targets, hitting hexproof/shroud/protection-from-black lands (rulings 1–2) while sparing ordinary basics.
  - Static ability loss (e.g. Dress Down / Blood Moon removing `{C}` mana ability) makes a land no longer match `could_produce: Colorless`; granting `{T}: Add {C}` makes it match.
  - Cannot cast overloaded when instructed to cast without paying mana cost (ruling 4); mana value stays 2 regardless of overload or cost changes (ruling 3).
  - Migrated `mh2.obsidian_charmaw` existing tests stay green.

### 2. Multi-card `ExileFromHand` alternative cost + spell control steal & retarget verification (Commandeer)

- **CR rule & noun:** CR 118.9 / 601.2h (alternative cost paid by exiling N cards from hand); CR 108.4a (changing controller of a spell on the stack); CR 115.7d–e (choosing new targets from the new controller's perspective).
- **Precedents:**
  - **Phase:** `crates/engine/src/game/casting_costs.rs` (`exile_from_hand_for_cost_filters_eligible_hand_cards`, `exile_from_hand_for_cost_rejects_when_insufficient_eligible_cards`, excludes source card itself); `effects/gain_control.rs` + `effects/change_targets.rs`.
  - **Forge:** `forge-gui/res/cardsfolder/c/commandeer.txt` (`Cost$ ExileFromHand<2/Card.Blue+Other>`, `SP$ ControlSpell` + `DB$ ChangeTargets | Optional$ True`); `ControlSpellEffect.java`.
  - **XMage:** `Mage.Sets/src/mage/cards/c/Commandeer.java` (`AlternativeCostSourceAbility(new ExileFromHandCost(new TargetCardInHand(2, filter)))`, `spell.setControllerId(controller.getId())`, `spell.chooseNewTargets(...)`).
- **Single owner:** `PaymentCost::All` / `CostComponent::ExileFromHand { predicate, remaining, toward }` (already merged by `CostComponent::merge_hand_exiles` in `play.rs:1656`!) paired with `AlternativeCost::exile_from_hand_count()` (replacing or augmenting `exile_from_hand()` so count >= 2 is reported accurately in `action.rs` offer labels and `ability_description`). Stack control change is already owned by `Effect::GainControl` (`resolution.rs:5975`) and retargeting by `Effect::ChangeTarget { what, may_keep: true }` (`retarget.rs`).
- **Managym choice:** Verify that `PaymentCost::All([ExileFromHand(blue), ExileFromHand(blue)])` on `AlternativeCost::Pay`:
  1. Requires at least **two distinct** other blue cards in hand (`hand_exile_objects` excludes Commandeer itself — rulings 6–7),
  2. Merges into a single `CostComponent::ExileFromHand { remaining: 2, toward: Toward::Alternative }` without letting one card pay twice,
  3. Composes with cost increases / additional costs (ruling 8),
  4. Renders a clear offer label ("Exile two blue cards from your hand instead of paying the mana cost") rather than hardcoded singular "Exile a card".
  Also verify `Effect::GainControl` + `Effect::ChangeTarget` on stack spells ensures:
  - Permanent noncreature spells (artifact, enchantment, planeswalker, Aura) enter the battlefield under the new controller (`spell.controller`),
  - Instant/sorcery spells execute "you" / "opponent" for the new controller and go to their **owner's** graveyard on resolution (rulings 2, 5),
  - `Decision::Retarget` runs *after* `GainControl` and evaluates relative target restrictions ("target creature you control", hexproof) from the new controller's perspective, keeping illegal targets if no legal change exists (rulings 2–3),
  - Copies created by cast triggers (e.g. storm/replicate) remain controlled by the original caster (ruling 4).
- **Consumer projection:** `CostComponent::ExileFromHand` already projects `remaining` into `policy_input/choices.rs` (`AskTerm::ExileFromHand`), `Observation`, `text_observation`, and Academy. Update `action.rs:762` description for `remaining > 1` and verify both `card_frames` layouts + waiting-seat privacy (other blue cards in hand stay private until exiled at 601.2h).
- **Rust test scenarios:**
  - Cast Commandeer for `{5}{U}{U}` and via alternative cost exiling 2 distinct blue cards; verify uncastable with only 0 or 1 other blue card in hand (cannot exile itself — rulings 6–7); verify additional cost (e.g. Thalia `{1}`) still applies on alternative cast (ruling 8).
  - Steal opponent's instant/sorcery with targets (e.g. Lightning Bolt / targeted buff "target creature you control") -> controller flips before retargeting, can redirect to opponent or keep target, spell resolves for thief and goes to owner's graveyard (rulings 2, 3, 5).
  - Steal opponent's noncreature permanent spell (artifact/planeswalker/Aura) -> enters under thief's control; creature spell is NOT a legal target.
  - Steal spell with storm/replicate cast trigger -> cast trigger copies remain under original caster's control (ruling 4).
  - Steal spell with buyback paid -> returns to owner's hand (ruling 1, if a buyback card is in catalog; check catalog during implement).

### 3. Mana-value-X hand-exile alternative cost (`PaymentCost::ExileFromHandManaValueX`) + non-monotone X announcement (Disrupting Shoal)

- **CR rule & noun:** CR 107.3b / 107.3c (value of X defined by the mana value of an object exiled as an alternative cost), CR 118.9, CR 202.3e (X = 0 in hand, X = chosen value on stack), CR 601.2b, CR 601.2h.
- **Precedents:**
  - **Phase:** `crates/engine/src/game/casting_costs.rs` L3506 (`x_is_mana_value`), L14062–14075 (CR 107.3c: sets `chosen_x` from the pitched card's `effective_mana_value()`, using combined MV for split cards in hand per CR 202.3d + 709.4b; defers exile until payment commit so hand card identity never leaks if canceled).
  - **Forge:** `forge-gui/res/cardsfolder/d/disrupting_shoal.txt` (`Cost$ ExileFromHand<1/Card.Blue+Other+cmcEQX/blue card> | Announce$ X`).
  - **XMage:** `Mage.Sets/src/mage/cards/d/DisruptingShoal.java` + `DisruptingShoalTest.java` (tests mana payment equal/unequal, blue card pitch setting stack MV to `X + 2` blocking Spell Snare, split/fuse card using combined MV in hand, and targeting any spell regardless of MV).
- **Single owner:** `PaymentCost::ExileFromHandManaValueX(Box<CardPredicate>)` in `managym/state/src/ability.rs` (exact sibling of `PaymentCost::SacrificeManaValueX(SacrificeCost)` at `ability.rs:4085`).
- **Managym choice:**
  - `PaymentCost::announces_x()` returns `true` for `ExileFromHandManaValueX` (so `AlternativeCost::announces_x()` is automatically `true`!).
  - `CostComponent::for_cast(cost, x)` lowers `ExileFromHandManaValueX(pred)` to `CostComponent::ExileFromHand { predicate: pred with exact_mana_value == x, remaining: 1, toward: Toward::Alternative }` (matching how `SacrificeManaValueX` pins exact MV once X is announced).
  - In `play.rs` (`x_announcements` / `spell_x_options`), when the selected cast route has `ExileFromHandManaValueX(pred)` (non-monotone X with gaps!), collect the sorted distinct mana values of `hand_exile_objects(player, Some(object), pred)` (excluding the spell itself) instead of bisecting/stopping at `X = 0`! Filter each candidate X through payability (handles cost increases like Thalia/Trinisphere), target availability, and cast prohibitions.
  - Because X is announced as part of casting (CR 601.2b), `spell.x = X` automatically gives stack mana value `X + 2` (CR 202.3e, ruling 2), `object_mana_value(hand_card)` automatically treats `{X}` in a hand card's cost as 0 (ruling 1) and split cards as combined MV (CR 709.4b), and Disrupting Shoal's spell effect is simply `TargetClause(any spell on stack)` -> `If(Compare(Property(Target, ManaValue), Eq, X))` -> `Counter(Target)` (ruling 3).
- **Consumer projection:** Register `PaymentCost::ExileFromHandManaValueX` in `ability_description`, `record_vocabulary`, `policy_input` (choices + catalog tokens), `effect_execution`, and `observability.rs`. In `action.rs`, describe the alternative-cost prompt cleanly ("Exile a blue card with mana value X from your hand instead of paying the mana cost"). Preserve hidden hand privacy: opponent only learns the exiled card when payment completes (601.2h), not before; X is public once announced on stack.
- **Rust test scenarios (including XMage `DisruptingShoalTest`):**
  - Cast for `{X}{U}{U}` with X matching target's MV -> counters; with X != target's MV -> resolves and does nothing (ruling 3, XMage `testWithManaPaymentEqual`/`Different`).
  - Cast via alternative cost pitching a MV-4 blue card (when hand has MV-1 and MV-4 blue cards — verifies non-monotone gap handling!) -> counters MV-4 spell; Disrupting Shoal on stack has MV `4 + 2 = 6` so Spell Snare (MV 2) cannot target it (ruling 2, XMage `testWithBlueCardsInHand`).
  - Pitch a blue card with `{X}` in its mana cost (e.g. a second Disrupting Shoal, MV 2 in hand) -> sets X = 2 (ruling 1).
  - Pitch a blue split card (e.g. Fire // Ice or Wear // Tear? Fire // Ice is blue MV 4) -> sets X = combined MV, NOT single half's MV (XMage `testWithFuseCardCounterCMC`).
  - Pitch an MDFC (e.g. Beyeen Veil // Beyeen Coast) -> uses front face MV (2); cannot pitch Disrupting Shoal to itself; cost increase (Thalia `{1}`) still requires paying `{1}` alongside pitching.
  - Cast for `{0}{U}{U}` (X = 0) to counter a 0-MV spell (e.g. Inevitable Betrayal / Mox).

### 4. Relative additional-spell cap (`Modification::CantCastMoreThanAdditional`, Irencrag Feat)

- **CR rule & noun:** CR 601.3 / 611.2a ("can cast only [N] more spell[s] this turn" — a continuous rule-modifying effect on a player lasting until end of turn, counting spells cast *after* resolution).
- **Precedents:**
  - **Phase:** `crates/engine/src/game/restrictions.rs` L79–90 (resolves player-scoped continuous restriction onto `SpecificPlayer` at resolution so it lasts until end of turn independent of source).
  - **Forge:** `forge-gui/res/cardsfolder/i/irencrag_feat.txt` (creates an `Effect` with a `StaticRem` watcher remembering spells cast after resolution + `CantBeCast` checking `Remembered$Amount`).
  - **XMage:** `Mage.Sets/src/mage/cards/i/IrencragFeat.java` + `IrencragFeatTest.java` (snapshots `CastSpellLastTurnWatcher` count at resolution and blocks casts once `currentCount - snapshot >= 1`; tests casting 2 spells before Feat + 1 after, casting instant on stack before Feat resolves, and restriction expiring next turn).
- **Single owner:** Extend `Modification` in `managym/state/src/effect.rs` with `CantCastMoreThanAdditional { spells: Box<CardPredicate>, count: u8 }` (printed-definition variant). At `Effect::ApplyContinuous` resolution (`managym/src/flow/resolution.rs`), evaluate the affected player's matching `spells_cast_this_turn` count (`already`) and record runtime `Modification::CantCastMoreThan { spells, each_turn: already.saturating_add(count) }` with `EffectDuration::EndOfTurn`!
- **Why this single runtime representation wins:**
  - Reuses the existing `Modification::CantCastMoreThan` runtime record, `PlayerPlayRules.cast_prohibitions`, `Observation`, `PolicyInput`, `text_observation`, and Academy with ZERO new runtime state, ZERO extra hot-path checks, and ZERO digest changes to existing `CantCastMoreThan` cards (`Deafening Silence`, `Archon of Emeria`, `High Noon`, `Fires of Invention`).
  - Exact CR semantics on every tricky interaction:
    - Cast 2 spells before Irencrag Feat resolves -> `already = 3` (including Feat) -> records `each_turn = 4` -> can cast 1 more spell (ruling 1, XMage `castThirdNotOnStack`).
    - Under Rule of Law / Archon of Emeria (`each_turn = 1`), both prohibitions apply and the stricter one wins (`can't` beats `can`, ruling 2).
    - Casting a second Irencrag Feat as your one more spell -> first Feat's `each_turn = k+1` still blocks any further spell.
    - Copying Irencrag Feat while original is on stack -> both resolve with `already = k` -> both set `each_turn = k+1` -> still 1 more spell after both resolve (and casting an instant between copy and original hits the copy's `k+1` cap).
    - Doesn't block land plays or activated abilities (ruling 4); beats free-cast permissions like suspend/cascade/flashback (ruling 3); expires at cleanup (XMage `nextTurn`).
- **Consumer projection:** Printed `CantCastMoreThanAdditional` is handled in `ability_description`, `record_vocabulary`, `observability.rs`, `effect.rs` (`Walk`/`map_amount`/etc.); runtime continuous effect projects through existing `Modification::CantCastMoreThan` across `Observation`, `PolicyInput`, `text_observation`, and Academy!
- **Rust test scenarios (including XMage `IrencragFeatTest`):**
  - Cast 2 spells, then Irencrag Feat -> adds `{R}{R}{R}{R}{R}{R}{R}`, allows casting 1 more spell, blocks a 2nd spell (ruling 1, XMage `castThirdNotOnStack`).
  - Cast instant in response to Irencrag Feat before it resolves -> still allows 1 spell after Feat resolves (XMage `castOnStack`).
  - Rule of Law / Archon of Emeria active -> Irencrag Feat does not allow an extra spell (ruling 2).
  - Free-cast permission (e.g. flashback / exile play grant) is still blocked after the 1 more spell (ruling 3).
  - Land plays and activated abilities remain legal after the 1 more spell (ruling 4); next turn restriction is gone (XMage `nextTurn`).
  - Second Irencrag Feat cast as the 1 more spell leaves 0 further spells; copied Irencrag Feat still allows 1 more spell after both resolve.

### 5. Resolution revealed-card counter (`EffectValue::CardsRevealedThisWay`, Madcap Experiment)

- **CR rule & noun:** CR 701.20a, CR 608.2c ("the number of cards revealed this way" — counted across the entire reveal action, surviving subsequent zone moves within the same resolution).
- **Precedents:**
  - **Phase:** `crates/engine/src/game/effects/reveal_until.rs` (tracks full revealed set separately from hit/miss destinations so follow-up effects read `FilteredTrackedSetSize` after moving the hit to battlefield and misses to bottom).
  - **Forge:** `forge-gui/res/cardsfolder/m/madcap_experiment.txt` (`DigUntil` with `RememberRevealed$ True` + `DB$ DealDamage | NumDmg$ X` where `X: Remembered$Amount`).
  - **XMage:** `Mage.Sets/src/mage/cards/m/MadcapExperiment.java` (captures `int damage = toReveal.size()` before moving `toBattlefield` and bottoming `toReveal`, then calls `controller.damage(damage, ...)`).
- **Single owner:** `FrameResults.cards_revealed: i32` (`managym/src/flow/decision.rs`, parallel to `cards_drawn`, `life_lost`, `surveilled_top`, `countered`) + `EffectValue::CardsRevealedThisWay` (`managym/state/src/ability.rs`).
- **Managym choice:**
  - In `Effect::Reveal`, set `frame.results_mut().cards_revealed = objects.len() as i32`.
  - In `Effect::RevealUntil`, set `cards_revealed = (found.len() + passed.len()) as i32` on the child `select_scope` (and inherit `cards_revealed` into `select_scope` just like `counters_put`), so after `Move(Selected, Battlefield)` and `Move(Unselected, Library, Bottom, random_order: true)`, `Effect::DealDamage { what: You, amount: CardsRevealedThisWay }` reads the exact total revealed count!
  - Order of execution matches CR 608.2c & Platinum Emperion combo: (1) reveal until artifact, (2) put artifact onto battlefield (its static "Your life total can't change" is immediately active!), (3) put rest on bottom in random order, (4) Madcap Experiment deals damage to you equal to `CardsRevealedThisWay`, (5) ETB triggers of the artifact only go on the stack after Madcap Experiment finishes resolving (ruling 3).
- **Consumer projection:** Register `EffectValue::CardsRevealedThisWay` in `ability_description`, `record_vocabulary`, `value.rs`, `resolution.rs`, `compiler/facts.rs`, `observability.rs`, and `effect_execution` (if `FrameResults` projects counters in suspended continuations — check `effect_execution.rs` during implementation!).
- **Rust test scenarios:**
  - Artifact is 3rd card from top -> puts artifact onto battlefield, puts 2 non-artifacts on bottom in random order, deals 3 damage to controller (includes artifact — ruling 1).
  - Artifact is top card -> puts artifact onto battlefield, deals 1 damage.
  - No artifact in library (e.g. 5 cards) -> reveals whole library, puts all 5 on bottom in random order, deals 5 damage (ruling 4); empty library -> 0 damage.
  - Artifact with "Your life total can't change" (Platinum Emperion or continuous equivalent) / artifact with ETB trigger -> artifact is already on battlefield when damage is dealt, and ETB trigger is placed on the stack only after Madcap Experiment finishes resolving (rulings 2–3).
  - Hidden-info / viewer-privacy check: all revealed cards become publicly known when revealed, then randomized bottom placement forgets exact bottom order.

### 6. Shared play-grant group quota (`PlayTerms.group_limit` + `CastPermissions` group remaining, March of Reckless Joy)

- **CR rule & noun:** CR 601.1a / 305.1 / 608.2c ("You may play up to N of those cards until [duration]" — a shared play quota across a linked batch of exiled cards, counting both land plays and spell casts over the entire grant duration).
- **Precedents:**
  - **Phase:** No direct `group_limit > 1` precedent found in `casting.rs` / `restrictions.rs`.
  - **Forge:** `forge-gui/res/cardsfolder/m/march_of_reckless_joy.txt` + `StaticAbilityContinuous.java` L933 (`MayPlayLimit$ 2`) — **NOTE BUG IN FORGE:** Forge checks `stAb.getMayPlayTurn() < mayPlayLimit` (resets per turn, wrongly allowing 2 plays this turn + 2 next turn = 4!).
  - **XMage:** `Mage.Sets/src/mage/cards/m/MarchOfRecklessJoy.java` (`MarchOfRecklessJoyWatcher`) — **NOTE BUG IN XMAGE:** watches only `EventType.SPELL_CAST`, forgetting `PLAY_LAND`, so land plays don't consume the 2-card cap!
- **Single owner:** `PlayTerms` (`managym/state/src/permission.rs`) + `CastPermissions` (`managym/src/flow/cast_permission.rs`), extending the existing `one_of: bool` + `PlayGrant.group: Option<u32>` mechanism rather than creating a second group system.
- **Managym choice:**
  - Keep `PlayTerms.one_of: bool` unchanged for `0.4.x` JSON and digest compatibility, and add `#[serde(default, skip_serializing_if = "Option::is_none")] pub group_limit: Option<u8>` (with helper `PlayTerms::effective_group_limit(&self) -> Option<u8>` returning `self.group_limit.or(self.one_of.then_some(1))`).
  - On `CastPermissions`, add `#[serde(default, skip_serializing_if = "Vec::is_empty")] pub group_remaining: Vec<(u32, u8)>` storing `(group_id, remaining)` ONLY when `remaining > 1` (so existing `one_of` grants allocate nothing and preserve exact `0.4.x` state digests!).
  - Rename/generalize `CastPermissions::end_group_of(object, key)` -> `consume_group_of(object, key)` (called by `spend_play_route` on BOTH `play_land` at `zones.rs:1507` and `cast_spell` at `play.rs:1918`!):
    - If `group` has a `group_remaining` entry > 1, decrement it (`2 -> 1`, removing the entry once it hits 1 so the next play ends the group cleanly).
    - Otherwise (no `group_remaining` entry, meaning 1 play remained — covers both `one_of` and the 2nd play of `group_limit: Some(2)`!), remove all remaining grants in that group!
  - Prune stale `group_remaining` entries whenever cleanup removes expired grants of a group.
  - Note: Also check `CastPermissions::is_empty()` and `next_group()`!
- **Consumer projection (all 5 active consumers):**
  - `CastPermissionData` (`managym/src/agent/observation.rs`, `play_grant.rs`, `experience.rs`, `python/bindings.rs`): keep `pub one_of: bool` unchanged (`0.4.x` public API) and add `#[serde(default, skip_serializing_if = "Option::is_none")] pub group_remaining: Option<u8>` (set to `Some(rem)` when `rem > 1`, or `None` when `rem == 1` where `one_of: true` already states "only one of its group" — wait: what about two distinct batches, or distinguishing `rem == 2` vs `rem == 1`? With `one_of: group.is_some() && remaining == 1` and `group_remaining: (remaining > 1).then_some(remaining)`, `one_of` stays `true` for all existing `one_of` grants AND flips to `true` after playing 1 of 2 from March of Reckless Joy, while `group_remaining: Some(2)` distinguishes the 2-plays-left state! Zero drift on existing fixtures/digests!).
  - `PlayGrantExtension` (`managym/src/policy_input/mod.rs`, `coverage.rs`, `tests.rs`): add `#[serde(skip_serializing_if = "Option::is_none")] pub(crate) group_remaining: Option<u8>` (projected in both `card_frames` layouts via `PlayGrantExtension`, omitted when `None`).
  - `ability_description/static_ability.rs`: emit `"Up to {n} of those cards"` for `group_limit: Some(n)` (`n > 1`).
  - `manabot/semantic/text_observation.py` + `tests/semantic/test_text_observation.py`: render `group_remaining` (e.g. `"up to {n} of its group"`).
  - `academy/ui/src/lib/types.ts` + `academy/ui/src/lib/board/inspect.ts`: add `group_remaining?: number` and render `"up to N of its group"`.
  - Regenerate `export_experience_protocol` schema if `Experience` embeds `CastPermissionData`.
- **Rust test scenarios:**
  - Exile 4 cards (`X = 4`), play 1 land + cast 1 spell across this turn and next turn -> 3rd exiled card is no longer playable (catches BOTH XMage's land-play bug and Forge's per-turn reset bug!).
  - Play 2 spells on the same turn -> remaining exiled cards lose playability; cast spell that gets countered still consumes 1 of the 2 plays.
  - Exiled cards are chosen as you play them, not at resolution (ruling 1); unplayed cards expire after the end of your next turn.
  - Two separate casts of March of Reckless Joy create two independent groups of 2.
  - Additional cost: exile any number of red cards from hand (`{2}` reduction each), can over-exile beyond `{X}`, cannot reduce `{R}` pip (ruling 2); stack MV is `X + 1` regardless of cost reduction (ruling 3).
  - Projection tests: `Observation`, `PolicyInput` (both `card_frames`), `text_observation`, fork & replay parity showing `group_remaining: Some(2)` -> `one_of: true, group_remaining: None` -> grants gone.

## Slices

### `slice-1-composing` (16 cards + 1 token, zero engine-flow changes)

- **New token in `managym/cards/data/tokens.json`:**
  - `token.angel_warrior_4_4_w_flying` (`scryfall_id: "91098481-46c2-49bf-8123-e9cab2f22b84"`, `tznr #1`, 4/4 white Angel Warrior with flying).
- **Cards (all canonical first paper printings verified in snapshot):**
  - `a_c`:
    - `aer.metallic_rebuke` (Oracle `c4920e95-a6fc-4373-a0d6-244f51851364`, printing `f712ac26-dca4-459b-84c1-010597007f60`) — `{2}{U}` Instant, Improvise, Counter target spell unless its controller pays `{3}`.
    - `avr.cloudshift` (Oracle `6879f5ce-7a1b-4606-bad1-885779b0d456`, printing `35b06c8f-5f08-43bd-a548-2a98ba30fd41`) — `{W}` Instant, Exile target creature you control, then return that card to the battlefield under your control.
    - `chk.desperate_ritual` (Oracle `3620ab8f-b693-4225-bb96-5ca3cb3fa465`, printing `c8bdb92a-7bdb-434b-8cc0-873969faf566`) — `{1}{R}` Instant — Arcane, Add `{R}{R}{R}`, Splice onto Arcane `{1}{R}`.
    - `chk.lava_spike` (Oracle `2837888c-bfa8-4955-9334-0605ad409f7e`, printing `60b2fae1-242b-45e0-a757-b1adc02c06f3`) — `{R}` Sorcery — Arcane, 3 damage to target player or planeswalker.
  - `m`:
    - `mh2.inevitable_betrayal` (Oracle `aa5e9269-b1db-4bf0-a548-24f999f60e44`, printing `71725895-38cd-4017-bbf0-0b7dc9b5db60`, **use `#47`, NOT promo `pmh2 #47s` or `#390`**) — No mana cost, Sorcery, Suspend 3—`{1}{U}{U}`, Search target opponent's library for a creature card, put onto battlefield under your control, then that player shuffles (pattern: `mmq.bribery` + `tsp.living_end`).
    - `mh3.kozileks_command` (Oracle `2f2c549d-0293-4b9d-b9a8-ff392800f3a5`, printing `92585587-cfdc-406a-9114-4f6dd8802c37`) — `{X}{C}{C}` Kindred Instant — Eldrazi, `Program::Modes(2, 2)`: (1) target player creates X `token.eldrazi_spawn`, (2) target player scries X then draws 1, (3) exile target creature MV <= X, (4) exile up to X (`min: 0, max_x: true`) target cards from graveyards.
    - `mh3.legion_leadership` (Oracle `ad225ec2-ff3a-48f6-81a7-dfdd1b75e1f7`, printing `7676abd9-0a3d-4721-b17b-778d2e3c2e25`) — MDFC: `{1}{R/W}` Instant, double target creature's power (`fdn.bulk_up` pattern) + first strike until EOT; Back `Legion Stronghold`: Land, enters tapped, `ChooseOne` `{R}` or `{W}`.
    - `mid.faithful_mending` (Oracle `b997a982-09e1-4ae1-a972-3c2e5f101e8c`, printing `50752ca9-ea85-4c4b-9bf5-4f8759a7dcec`) — `{W}{U}` Instant, gain 2 life, draw 2, discard 2, Flashback `{1}{W}{U}`.
    - `mid.otherworldly_gaze` (Oracle `be668c2d-71ea-4346-8980-1fbf5e4cbed3`, printing `9cebee20-869e-45ed-9ddc-843faf4032ad`) — `{U}` Instant, Surveil 3, Flashback `{1}{U}`.
    - `mrd.molten_rain` (Oracle `e9774695-b2f1-4014-8504-04b2339be568`, printing `f888b4d4-31f9-4322-8225-4d7e7a9f4dd5`) — `{1}{R}{R}` Sorcery, `TargetClause(land)` -> `Destroy(Target)`, `If(TargetMatches(nonbasic))` `DealDamage(2, TargetController)` (reads LKI when destroyed AND live when indestructible!).
  - `n_r`:
    - `nph.marrow_shards` (Oracle `be2ae8dc-afae-4bcf-8a97-08a2764d1148`, printing `53ca60ee-e54b-4a28-b6a6-7bf3503c35b4`) — `{W/P}` Instant, 1 damage to each attacking creature.
  - `s_z`:
    - `thb.cling_to_dust` (Oracle `9c44e556-4c7a-48bf-a108-c584f69c2cfa`, printing `52c2de5f-e486-4cfe-9fb6-be0078ce5f93`) — `{B}` Instant, `TargetClause(card in graveyard)` -> `Move(Target, Exile)` -> `If(TargetCardExiled(Creature))` gain 3 life else draw 1; Escape `{3}{B}`, exile 5 other cards from your graveyard (`thb.uro` / `bro.carrion_locust` patterns).
    - `usg.meltdown` (Oracle `8fd85a54-f0c7-4e9f-a4b4-b9b513b98d95`, printing `9e7a967a-35a0-4e5c-a32b-123a9cfdb79e`) — `{X}{R}` Sorcery, Destroy `Each` artifact with `max_mana_value: X`.
    - `znr.beyeen_veil` (Oracle `b03de49d-246f-44e2-9487-9e4e43ec7be4`, printing `5f411f08-45dd-4d73-8894-daf51c175150`) — MDFC: `{1}{U}` Instant, opponent creatures get `-2/-0` until EOT; Back `Beyeen Coast`: Land, enters tapped, `{T}: Add {U}`.
    - `znr.cleansing_wildfire` (Oracle `993b92f4-4160-4171-9e67-90dc935030fe`, printing `492d77e5-acc6-41b8-8930-f39d69234919`) — `{1}{R}` Sorcery, Destroy target land, `ForPlayer(TargetController)` `May` search basic land onto battlefield tapped + shuffle, draw 1 (`con.path_to_exile` / `grn.assassins_trophy` pattern).
    - `znr.emerias_call` (Oracle `6ec2a242-9068-4ee2-8ac8-8341cc570f56`, printing `c470539a-9cc7-4175-8f7c-c982b6072b6d`) — MDFC: `{4}{W}{W}{W}` Sorcery, create two `token.angel_warrior_4_4_w_flying` + `ApplyContinuous` indestructible `UntilYourNextTurn` on `Each` non-Angel creature you control; Back `Emeria, Shattered Skyclave`: Land, `EntersTappedUnless(Pay(Life(3)))`, `{T}: Add {W}` (`znr.shatterskull_smashing` pattern).
- **Non-trivial test scenarios to cover for composing cards:**
  - `thb.cling_to_dust`: escaping Cling to Dust targeting one of the 5 cards exiled to pay its escape cost makes the target illegal at resolution -> fizzles (no life, no draw — ruling 3); enchantment creature gives 3 life only (ruling 2); escaped spell returns to graveyard, not exiled (ruling 6).
  - `chk.desperate_ritual`: splicing Desperate Ritual onto Lava Spike (or another Desperate Ritual) adds `{R}{R}{R}` on resolution; cannot splice onto itself; fizzles completely if Lava Spike's target becomes illegal (rulings 1–5); not a mana ability (uses stack and can be countered).
  - `znr.cleansing_wildfire` & `mrd.molten_rain`: targeting an indestructible land still lets its controller search + you draw (Cleansing Wildfire) / still deals 2 damage to nonbasic land's controller (Molten Rain); fizzling target does nothing; Molten Rain on basic land deals 0 damage.
  - `mh2.inevitable_betrayal`: uncastable from hand normally (ruling 15) and via Snapcaster-style own-mana-cost flashback (ruling 1); suspend exile doesn't use stack & needs no target until cast (rulings 3, 5, 6); last time counter removed allows optional cast ignoring sorcery timing (ruling 11); can fail to find creature in opponent's library and opponent still shuffles (ruling 16).
  - `mh3.kozileks_command`: X=0 legal (creates 0 spawns, scries 0 then draws 1, exiles MV 0 creature, exiles 0 graveyard cards); partial fizzle still resolves remaining legal modes (ruling 1); Kindred card type counts for Delirium/Tarmogoyf and Eldrazi subtype (rulings 3–4); `{C}{C}` strictly requires colorless mana.
  - `mh3.legion_leadership`: negative power doubling (CR 701.10b: power -2 gets -2/-0 -> -4) + positive power doubling + MDFC front/back rules (rulings 1–7).
  - `znr.emerias_call`: creatures entering *after* Emeria's Call resolves do NOT gain indestructible (ruling 4); Angels created or already controlled do NOT gain indestructible; lasts until your next turn; back face boltland pay-3-life vs enters tapped.
  - `avr.cloudshift`: dodges targeting spell, sheds Auras/counters/Equipment, token does not return, stolen creature returns under your control indefinitely (rulings 1–4).
  - `aer.metallic_rebuke`: Improvise cannot pay `{U}` (ruling 3), tapped mana-ability artifact cannot also improvise (ruling 4), tapping Equipment does not tap equipped creature (ruling 6), opponent paying `{3}` avoids counter.
  - `nph.marrow_shards`: `{W/P}` playable for `{W}` or 2 life, unpayable with life at <= 1 life, hits only attacking creatures, still white with MV 1 (rulings 1–5).
- **Card test roots & focused Cargo filters:**
  - `managym-cards --test a_c --test m --test n_r --test s_z --test catalog` with filters `aer::metallic_rebuke | avr::cloudshift | chk::desperate_ritual | chk::lava_spike | mh2::inevitable_betrayal | mh3::kozileks_command | mh3::legion_leadership | mid::faithful_mending | mid::otherworldly_gaze | mrd::molten_rain | nph::marrow_shards | thb::cling_to_dust | usg::meltdown | znr::beyeen_veil | znr::cleansing_wildfire | znr::emerias_call`.

### `slice-2-could-produce-predicate` (Unification + 1 card)

- **Engine work:** Move `could_produce: Option<Color>` to `CardPredicate` (`PredicateNode::Has(Symbol::CouldProduce(Color))`), wire `PredicateTarget` + `LayerBoard` + `PredicateDomain` + `ability_description` + `authoring/rows.rs`.
- **Deleted symbols:** `ObjectSelector::Each.could_produce` field (`managym/state/src/ability.rs`) and its ad-hoc `could_produce` filter branch in `managym/src/flow/resolution.rs`, `managym/src/flow/layers.rs`, and `managym/state/src/authoring/rows.rs`.
- **Migrated card:** `mh2.obsidian_charmaw` (`managym/cards/data/mh2.json`).
- **New card:** `mh2.break_the_ice` (Oracle `22ec98d2-0ac5-48a2-b48b-c6a98f35ecf0`, printing `01ca9568-06b6-4c57-b1f6-8a74ec2a2b91`, root `m`).
- **Focused Cargo filters:** `managym-cards --test m` (`mh2::break_the_ice | mh2::obsidian_charmaw`), `managym-cards --test catalog --test observability`, `managym-engine --lib` (`could_produce`), `managym --test rules_tests` (predicate/layer checks).

### `slice-3-pitch-costs` (Local primitive + 2 cards)

- **Engine work:**
  1. Multi-card `ExileFromHand` alternative-cost support (`AlternativeCost::exile_from_hand_count()`, plural offer label in `action.rs`, verify `PaymentCost::All([ExileFromHand, ExileFromHand])` + `merge_hand_exiles` + `GainControl`/`ChangeTarget` on stack spells).
  2. `PaymentCost::ExileFromHandManaValueX(Box<CardPredicate>)` + non-monotone X candidate enumeration in `play.rs` + `ability_description` / `record_vocabulary` / `policy_input` / `observability.rs`.
- **New cards:**
  - `csp.commandeer` (Oracle `ad7d854b-d303-40eb-acd6-03a8023e05e7`, printing `7e6e6204-c622-4efe-ac4f-8195528cec9c`, root `a_c`).
  - `bok.disrupting_shoal` (Oracle `2912d93d-ed51-41ef-b64f-3cb6581c09e5`, printing `15589745-4c0a-4edf-ad45-3b7fa45e70c5`, root `a_c`).
- **Focused Cargo filters:** `managym-cards --test a_c` (`csp::commandeer | bok::disrupting_shoal`), `managym-cards --test catalog --test observability`, `managym-engine --lib` (`record_vocabulary | effect_execution | policy_input`).

### `slice-4-resolution-counters-and-limits` (2 local primitives + 2 cards)

- **Engine work:**
  1. `Modification::CantCastMoreThanAdditional { spells, count }` lowering at `ApplyContinuous` resolution into `Modification::CantCastMoreThan { spells, each_turn: already_cast.saturating_add(count) }` + `ability_description` / `record_vocabulary` / `observability.rs`.
  2. `FrameResults.cards_revealed` + `EffectValue::CardsRevealedThisWay` populated by `Effect::Reveal` and `Effect::RevealUntil` + inherited across `select_scope` + `value.rs` / `resolution.rs` / `ability_description` / `record_vocabulary` / `observability.rs`.
- **New cards:**
  - `eld.irencrag_feat` (Oracle `2d550e17-7340-4b11-8b25-1d4f1a58f82f`, printing `b5bcf822-e129-45f6-9403-310ce9410f3b`, root `d_g`).
  - `kld.madcap_experiment` (Oracle `684e2237-b860-45bf-a053-a02cc7ed1527`, printing `05768b87-d2df-42fc-bf63-e471d31b32e3`, root `h_l`).
- **Focused Cargo filters:** `managym-cards --test d_g --test h_l` (`eld::irencrag_feat | kld::madcap_experiment`), `managym-cards --test catalog --test observability`, `managym-engine --lib` (`record_vocabulary | effect_execution`).

### `slice-5-group-play-quota-and-handoff` (1 local primitive + 1 card + handoff checks)

- **Engine work:** `PlayTerms.group_limit: Option<u8>` + `CastPermissions.group_remaining: Vec<(u32, u8)>` + `consume_group_of` (covering both spell casts and land plays) + end-to-end consumer projection (`CastPermissionData`, `PlayGrantExtension`, `Experience` + schema if embedded, Python bindings, `text_observation.py`, Academy `types.ts` + `inspect.ts`).
- **New card:** `neo.march_of_reckless_joy` (Oracle `3b3ecaf2-7e95-4b62-9bc0-a61985508808`, printing `780e1bf1-e392-40f2-9e84-764dedc5fcd4`, root `n_r`).
- **Focused Cargo filters:** `managym-cards --test n_r` (`neo::march_of_reckless_joy`), `managym-cards --test catalog --test observability`, `managym-engine --lib` (`record_vocabulary | effect_execution | policy_input`).
- **Final slice card-batch handoff checks (run in order under locks for native commands):**
  1. `uv run python scripts/build_managym_extension.py` (under both locks, `CARGO_BUILD_JOBS=1`)
  2. `uv run python scripts/cards/refresh_printings.py "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
  3. `uv run python scripts/refresh_card_fixture.py --bulk "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"`
  4. `cargo fmt --manifest-path managym/Cargo.toml --all -- --check`
  5. `cargo clippy --manifest-path managym/Cargo.toml --workspace --all-targets --all-features`
  6. Rust checks (`managym/`): `conformance_tests`, `-p managym-cards --lib printings::`, `-p managym-cards --test catalog`, `-p managym-cards --test observability`, `--test rules_tests oracle_rulings`, `--test rules_tests mechanic_rulings -- --nocapture`, `--test rules_tests cr_citations`, `-p managym-engine --lib state_edit`, plus `record_vocabulary`, `effect_execution`, and `policy_input` tests.
  7. Python checks (repo root):
     - `uv run --extra dev python -m pytest tests/infra/test_check_scryfall.py tests/infra/test_card_coverage_audit.py -q`
     - `uv run python scripts/cards/coverage.py report --batch .lf/scratch/batch.tsv`
     - `uv run --no-project python scripts/rulings_census.py` (audit all 16 touched sets, 0 missing rulings, 0 missing zero-ruling cards, 0 stale rows)
     - `uv run --no-sync python scripts/judge_qa_census.py check` (link any newly in-scope Judge Q&A rows)
     - `uv run --extra dev python -m pytest tests/semantic/test_text_observation.py -k "label or every_observed_field" -q`
     - `uv run --extra dev python -m pytest tests/model/test_input_readings.py tests/model/test_effect_vocabulary.py tests/model/test_admission.py tests/model/test_pinned_pilot.py -q`
     - `uv run --extra dev python -m pytest tests/env/test_observation.py -q` (and `tests/env/test_game_state_edits.py` if state-edit surfaces changed).

## Authoritative rulings plan (120 Scryfall rulings across 22 cards)

Raw Scryfall ruling text is cached locally in `.lf/scratch/scryfall_rulings_raw.json`. Once printings are refreshed, run `uv run --no-project python scripts/rulings_census.py --set <sets> --dump-missing` and write each card's dispositions into `managym/tests/fixtures/oracle_rulings/<set>.jsonl` (and `usg.meltdown` into `usg.none.txt`).

| Card | Set | Rulings | Witness / Disposition Plan |
|---|---|---:|---|
| `usg.meltdown` | `usg` | 0 | Add `usg.meltdown` to `usg.none.txt`; test X=0 (destroys 0-MV artifacts), X=2 (destroys MV<=2, spares MV>=3). |
| `znr.cleansing_wildfire` | `znr` | 1 | `tested`: target fizzles -> no search/no draw; legal indestructible target -> controller searches + you draw. |
| `chk.lava_spike` | `chk` | 1 | `tested`: Arcane subtype referenced by Splice (`chk.desperate_ritual`). |
| `mrd.molten_rain` | `mrd` | 1 | `tested`: fizzled target -> 0 damage; legal indestructible nonbasic -> 2 damage to controller; basic land -> 0 damage. |
| `bok.disrupting_shoal` | `bok` | 3 | All 3 `tested`: (1) X in hand card's cost is 0; (2) stack MV includes X even on alt cost (blocks Spell Snare); (3) targets any spell, no-op if MV != X. |
| `neo.march_of_reckless_joy` | `neo` | 3 | All 3 `tested`: (1) choose played cards when playing, up to 2 total (lands + spells) until end of next turn; (2) over-exiling red cards allowed, cannot reduce `{R}`; (3) stack MV = X+1 regardless of reductions. |
| `avr.cloudshift` | `avr` | 4 | 3 `tested` (dodges targeting spell, new object drops Auras/Equipment/counters, token doesn't return); (4) first sentence `tested` (indefinite control of returned stolen creature) / note multiplayer-leave-game part if split or test control persistence. |
| `eld.irencrag_feat` | `eld` | 4 | All 4 `tested`: (1) 1 more spell regardless of prior casts; (2) stricter cap (Archon/Rule of Law) still wins; (3) overrides free-cast permissions; (4) lands & activations still allowed. |
| `mh3.kozileks_command` | `mh3` | 4 | All 4 `tested`: (1) all targets illegal fizzles, partial legal resolves rest; (2) creature with `{X}` in cost has X=0 on battlefield; (3) Kindred grants Eldrazi subtype on noncreature; (4) Kindred counts as a card type in graveyard. |
| `kld.madcap_experiment` | `kld` | 4 | All 4 `tested`: (1) revealed count includes put artifact; (2) no priority/actions mid-resolution; (3) artifact ETB triggers wait until after resolution; (4) no artifact -> bottom library randomized + damage = library size. |
| `chk.desperate_ritual` | `chk` | 5 | All 5 `tested`: (1) reveal splices simultaneously, once per card per spell; (2) cannot splice onto itself; (3) targets chosen after splicing; (4) all targets illegal -> fizzles including mana; (5) uses stack, not a mana ability. |
| `nph.marrow_shards` | `nph` | 5 | 4 `tested` (white regardless of payment, MV=1, choose life vs `{W}` at announcement, cannot pay 2 life at <=1 life); (5) verify existing Phyrexian ruling disposition in `oracle_rulings/nph.jsonl` (reuse matching witness or `out-of-scope` informational note if catalog-standard). |
| `mh2.break_the_ice` | `mh2` | 6 | All 6 `tested`: (1) normal targets 1, overload targets 0; (2) overload hits hexproof/protection; (3) cost increases/reductions don't change MV; (4) free cast cannot choose overload; (5) snow = Snow supertype; (6) `could produce {C}` ignores tap state. |
| `mid.faithful_mending` | `mid` | 6 | All 6 `tested` (reuse/verify standard Flashback witnesses for rulings 1–6: timing, milled-to-GY flashback, always exiles leaving stack, flashback definition, cost mods/MV, priority on own turn). |
| `aer.metallic_rebuke` | `aer` | 6 | All 6 `tested`: (1) improvise after total cost calc; (2) MV unchanged; (3) cannot pay `{U}`; (4) artifact tapped/sacrificed for mana cannot improvise; (5) tapping artifact keeps static abilities; (6) tapping Equipment does not tap equipped creature. |
| `mid.otherworldly_gaze` | `mid` | 7 | All 7 `tested`: 6 Flashback rulings + Surveil 3 partition (all top / all GY / split). |
| `mh3.legion_leadership` | `mh3` | 7 | All 7 `tested`: (1) double power adds `+X/+0` at resolution (including negative power); (2–7) MDFC face legality, play vs cast, group play, put-onto-battlefield front-only, MV by zone, cannot transform (align with existing `mh3.jsonl` MDFC witnesses). |
| `csp.commandeer` | `csp` | 8 | 7–8 `tested`: (1) buyback returns to owner's hand (check if catalog has a buyback card -> `tested`, else `needs: ["buyback"]`); (2) controller changes before retargeting + "you"/"opponent" semantics; (3) optional legal retarget, forced keep if no legal change; (4) storm/replicate copies stay under original caster; (5) goes to owner's GY; (6) need 2 blue cards; (7) cannot exile itself; (8) additional costs still apply. |
| `znr.beyeen_veil` | `znr` | 9 | Align with existing `znr.jsonl` MDFC witnesses: (1) visual icon note -> `out-of-scope`; (9) Commander color identity -> `out-of-scope`; (2–8) `tested` (face legality, play vs cast, group play, MV by zone, cannot transform, put onto battlefield front-only, named-card face choice). |
| `thb.cling_to_dust` | `thb` | 10 | All 10 `tested`: (1) fizzle -> no life/draw; (2) enchantment creature -> 3 life only; (3) target one of 5 escape-exiled cards -> fizzles; (4–10) Escape timing, total cost/MV, returns to GY, multiple GY permissions, no second alt cost + additional costs apply, priority after entering GY, moves to stack immediately. |
| `znr.emerias_call` | `znr` | 10 | (4) `tested`: only creatures controlled at resolution gain indestructible (later entrants don't); (1–3, 5–10) same MDFC set as `znr.beyeen_veil` (visual icon & Commander color identity `out-of-scope`, rest `tested`). |
| `mh2.inevitable_betrayal` | `mh2` | 16 | All 16 `tested` (align with existing `mh2.jsonl` / `tsp.jsonl` Suspend + no-mana-cost witnesses: Snapcaster/own-mana-cost unpayable, Suspend 3 abilities, timing/target-free exile, face-up exile, special action not using stack, targets chosen on cast, suspended definition, counter upkeep trigger, last-counter trigger regardless of source, counter cast trigger, optional cast ignoring sorcery timing, no alt cost + additional costs apply, X=0 on free cast, MV=0, uncastable normally, fail-to-find creature in opponent's library). |

## Stress shapes (for `card-perf`)

1. **`mh2.break_the_ice` (and `mh2.obsidian_charmaw`) — `CardPredicate.could_produce` evaluation**
   - **Step:** Priority legal-target enumeration & Overload resolution (`permanent_matches_predicate` -> `permanent_producible_mana_types_on`).
   - **Growth axis:** Number of lands on battlefield (20–40 lands, mixed snow + duals + conditional/copy/replacement mana abilities) × mana abilities per land.
   - **Watch:** Ensure `CardPredicate.could_produce` short-circuits via `PredicateDomain` (never runs on predicates without `could_produce`), evaluates on a shared `LayerBoard`, and causes zero regressions on ordinary non-`could_produce` boards.
2. **`bok.disrupting_shoal` — Non-monotone X announcement from hand**
   - **Step:** Priority legal-action enumeration (`x_announcements` / `spell_x_options`) when casting via `AlternativeCost::Pay(ExileFromHandManaValueX)`.
   - **Growth axis:** Distinct mana values among blue cards in hand (e.g. 7–15 cards) × spells on stack × mana sources (with cost-increase statics like Thalia).
   - **Watch:** Candidate X set must be bounded by the deduplicated set of hand card mana values (never scanning `0..=255`!).
3. **`csp.commandeer` — 2-card hand-exile payment + multi-slot `Decision::Retarget`**
   - **Step:** Alternative-cost payment (`CostComponent::ExileFromHand { remaining: 2 }`) and `ChangeTarget` (`retarget.rs`).
   - **Growth axis:** Blue cards in hand (7–15 cards, interchangeable deduplication) × targets on a multi-target noncreature spell (e.g. Kozilek's Command with X=5).
4. **`mh3.kozileks_command` — Modal spell with `up to X` graveyard targets**
   - **Step:** Casting announcement (6 mode pairs × X values × up to X graveyard targets) and resolution (creating X Eldrazi Spawn tokens).
   - **Growth axis:** Available colorless/generic mana (X = 0..10) × cards in graveyards (10–30 cards).
5. **`neo.march_of_reckless_joy` — Variable hand-exile cost reduction + shared exile play-grant groups**
   - **Step:** Casting announcement (exile `0..=K` red cards for `2*k` reduction × X values) and priority legal-action enumeration over multiple active `group_remaining` exile batches.
   - **Growth axis:** Red cards in hand (0..10) × X × active exiled cards across 2–3 resolved batches.
6. **`aer.metallic_rebuke` — Improvise mana solver**
   - **Step:** Casting legality & payment solving with untapped artifacts (including artifacts with `{T}` mana abilities and Equipment).
   - **Growth axis:** Untapped artifacts on battlefield (10–25 artifacts, mixed mana-producing and non-mana).
7. **`chk.desperate_ritual` — Splice onto Arcane**
   - **Step:** Casting an Arcane spell (`Lava Spike`, `Disrupting Shoal`, or `Desperate Ritual`) with multiple spliceable cards in hand.
   - **Growth axis:** Multiple Arcane / Splice cards in hand (2–4 copies of Desperate Ritual + other Arcane cards).

## Pass log
- Pass 1 (done): slice-1 cards lava_spike, desperate_ritual, metallic_rebuke, cloudshift, otherworldly_gaze, faithful_mending, marrow_shards authored in `data/*.json` + witness tests (aer/avr/chk/mid/nph.rs). Remaining for slice-1: cling_to_dust, meltdown, molten_rain, cleansing_wildfire, inevitable_betrayal, kozileks_command, legion_leadership, beyeen_veil, emerias_call (+ angel token). Findings: cards need a stack target to be castable in tests (counterspells); Improvise test via `Action::WaterbendTap`; printings/fixtures/rulings refresh deferred to final slice.
- Pass 2 (done): slice-1 cling_to_dust, meltdown, molten_rain, cleansing_wildfire, beyeen_veil, emerias_call, legion_leadership + `token.angel_warrior_4_4_w_flying` (4/4 flying+vigilance) authored with witness tests; catalog test 69/69 (formatted). Left for slice-1: inevitable_betrayal (suspend + opp-library search, pattern mmq.bribery/tsp.living_end) and kozileks_command (Modes 2 of 4, X). Findings: a TargetClause's effects must use `"what"/"affected": "Target"` string, not a spec selector (catalog `authored_target_reads` audit); X announced via `choose_mode(x)` after `cast_owned`; hand size assertions must count after the cast. Escape-targeting-own-exiled-cost ruling test for Cling to Dust not yet written. Deferred still: printings/fixtures/census.
- Pass 3 (done): slice-1 inevitable_betrayal (suspend + opp-library steal) and kozileks_command (Modes 2-of-4, X) authored with witnesses; catalog 69/69. Slice-1 is card-complete except the Cling to Dust escape-fizzle and Legion Leadership negative-power witnesses. Findings: suspend free cast = step SelectCard offer, then `target_opponent`, `resolve_top`, `select_card`; X announced via `choose_mode(x)`, spec `max_mana_value: "X"` works on TargetClause; Gray Ogre is MV 3 (use Llanowar Elves for MV<=2). Slice-2 (could_produce -> CardPredicate, break_the_ice, obsidian_charmaw migration) not started.
- Pass 4 (done, uncommitted until catalog run returns): slice-2. `Symbol::CouldProduce(Color)` / wire `could_produce` on `CardPredicate` (domain ABILITIES|TYPES|SUBTYPES); `EachSelector.could_produce` and its branches in resolution/layers/facts/description/rows deleted (rows validates `Generic` on the predicate). `Game::collect_view_mana_types` is the shared per-permanent CR 106.7 collector; `DerivedStatus::could_produce` uses it directly and falls back to `permanent_producible_mana_types_on(&layer_board())` only when a source asks "what could other permanents produce" (Reflecting Pool). `mh2.obsidian_charmaw` migrated (could_produce inside clause); `mh2.break_the_ice` authored + `mod break_the_ice` (3 witnesses: snow/tapped-colorless targets, overload, Blood Moon). Finding: no snow basics in catalog — Dark Depths is the snow witness; Wastes is basic so Blood Moon keeps it (use Eldrazi Temple). Could-produce on graveyard/stack objects is now simply false, not a separate selector rule. Next: slice-3 (pitch costs: commandeer, disrupting_shoal). Still deferred: slice-1 ruling witnesses listed in pass 3, printings/fixtures/census.
- Pass 5 (done, committed): slice-3 pitch costs. `csp.commandeer` composes from `All[ExileFromHand x2]` + `GainControl` + `ChangeTarget may_keep` with no new engine type (offer/decision labels now say "two cards" via `AlternativeCost::exile_from_hand_count`). `bok.disrupting_shoal` adds `PaymentCost::ExileFromHandManaValueX` (lowered in `cast_nonmana` via `with_announced_hand_exile`); a pitch-X alternative is chosen before X (`alternatives_before_x`), X menu = distinct hand mana values (`hand_exile_mana_values`, gaps), castability probes each value. Tests: 2 commandeer + 4 shoal; catalog 69/69, engine lib record_vocabulary/effect_execution/policy_input/ability_description 352 ok. Remaining: slice-1 ruling witnesses (Cling to Dust escape fizzle, Legion Leadership negative power, Inevitable Betrayal fuller, Kozilek's Command), Shoal splice/Thalia/split-card witnesses optional, then handoff (printings refresh, scryfall/ruling fixtures, coverage report vs batch.tsv, census, rulings ledger).
- Pass 6 (done, committed 475e8b45f): slice-4. `Modification::CantCastMoreThanAdditional{spells,count}` lowers in `bind_modification` to `CantCastMoreThan` (already-cast matching spells + count). `FrameResults.cards_revealed` + `EffectValue::CardsRevealedThisWay` set by `Reveal` and `RevealUntil`, inherited by `select_scope`. Cards `eld.irencrag_feat`, `kld.madcap_experiment` (2+3 tests); engine lib filters (352), catalog 69, observability 124 pass. NOT yet built: slice-5 (`neo.march_of_reckless_joy`, `PlayTerms.group_limit`) — the earlier hand-off wrongly skipped slices 4/5. Still owed after slice-5: deferred slice-1/3 witnesses (Cling to Dust escape fizzle, Legion Leadership negative power, Kozilek's Command rulings, Shoal extras) and handoff checks (printings refresh: bulk file exists at coverage-inputs/default-cards-2026-12-18.jsonl.gz; new cards irencrag_feat/madcap_experiment/etc. need `git add -N` + refresh_printings). Test tips: multi-filter cargo tests go after `--`; background long builds and poll.
- Pass 7 (done, committed this pass): slice-5. `PlayTerms.group_limit` + `CastPermissions.group_plays` (`new_group`/`plays_left`/`consume_group_of`, pruned with grants); projected as `CastPermissionData.group_plays` (+ `one_of` true on the last play) to Observation JSON, Experience + protocol schema, PolicyInput extension, Python binding/pyi/pydantic, text_observation, Academy. `neo.march_of_reckless_joy` + 5 witnesses in neo.rs (n_r): two plays, land+spell across turns, expiry, independent groups, projection. Fixed last pass' mid-list `MODIFICATION_NAMES` insert (append-only). Python tests (need rebuilt extension) deferred to CI. Still owed: deferred slice-1/3 witnesses (Cling to Dust escape fizzle, Legion Leadership negative power, Kozilek's Command rulings, Shoal extras) and handoff checks (`git add -N`, refresh_printings, refresh_card_fixture, coverage report, rulings census, judge_qa_census, fmt check).
- Pass 8 (no code): `cargo fmt --all -- --check` clean (run from `managym/`). `coverage.py report` needs a built extension or `--catalog-json`; not run. Witnesses still unwritten; test support lives under `managym/cards/tests/` (find `pt_modifications` with grep there, not `tests/support`). Existing Legion Leadership test is at `tests/cards/mh3.rs:7867`, Cling to Dust at `tests/cards/thb.rs:2226`. Next: write 4 witnesses, then build extension (foreground, one build slot) and run handoff checks.
- Pass 9: Cling to Dust fizzle witness added (thb.rs) and passing. Still owed: Legion Leadership negative power, Kozilek's Command rulings, Shoal extras, extension build + handoff checks.
- Pass 10: Legion Leadership negative-power witness (mh3.rs, Wall of Omens + Dead Weight) passing. Run tests with `cargo test -p managym-cards --test m -- <filter>` from managym/. Still owed: Kozilek's Command rulings, Shoal extras, extension build + handoff checks.
- Pass 11: Kozilek's Command graveyard X=2 witness (mh3.rs) passing, committed. Still owed: Shoal extras (optional), extension build + handoff checks (refresh_printings, refresh_card_fixture, coverage report, census, judge_qa_census, python tests).
- Pass 12: extension built; refresh_printings + refresh_card_fixture done and committed; coverage.py --batch passes (22/22 ready, 0 problems). rulings_census: 120 missing rulings + usg.meltdown zero-ruling missing (0 stale). Next: `rulings_census.py --set aer,avr,bok,chk,csp,eld,kld,mh2,mh3,mid,mrd,neo,nph,thb,usg,znr --dump-missing`, map each ruling to existing tests per the Authoritative rulings plan table into managym/tests/fixtures/oracle_rulings/<set>.jsonl (+ usg.none.txt), group per set in one cargo run; then judge_qa_census check, Python tests, clippy, rust ledger checks.
- Pass 14: ledger rows added for 83/120 rulings (auto-matched + mapped to existing witnesses) and usg.meltdown in usg.none.txt; 37 rulings still missing (see .lf/scratch/missing_rulings.jsonl from census --dump-missing; each needs a new witness test or real reuse). Then run rules_tests oracle_rulings/mechanic_rulings, catalog, observability, judge_qa_census, python tests, fmt, clippy.

- Pass 15: znr/mrd rulings closed, 5 new witnesses (neo MV, thb enchantment-creature). Next: remaining census gaps per .lf/scratch/missing_rulings.jsonl; census summary field is required on ledger rows. Checks (catalog/observability/clippy/judge_qa) still deferred.
- Pass 16: 19 rulings ledgered via existing_tests (mh2, mid, chk, avr, nph), irencrag land-play witness + commandeer graveyard reuse. 11 remain: aer metallic_rebuke (improvise can't pay {U}), csp commandeer x2 (storm/replicate copies controlled by caster; buyback returns to hand), eld irencrag x2 (can't cast beyond other limits; restriction beats extra-cast permission), kld madcap x2, mh3 kozileks_command all-targets-illegal, neo march MV floor {R}, thb cling_to_dust self-target. Re-run `--dump-missing` for fresh stubs.

## Pass 17
Witnessed and ledgered 4 of 11 missing rulings (aer metallic_rebuke, mh3 kozileks_command, neo march_of_reckless_joy, thb cling_to_dust); tests pass in a_c/m/n_r/s_z (HEAD). 7 remain: csp commandeer x2 (storm copies controlled by caster; buyback returns to hand — Capsize absent from data, Grapeshot is tsp; find a buyback/replicate card or add via existing), eld irencrag_feat x2, kld madcap_experiment x2, mh2 inevitable_betrayal (may fail to find a creature; census dump now lists it). Build: `cargo test --no-fail-fast -p managym-cards --test <bin>... -- <filters>` under the locks.

## Pass 18
Witnessed and ledgered the last 7 rulings (commit 09dcc42b8): csp commandeer x2 (storm copy controller = caster; Corpse Dance buyback returns to hand), eld irencrag x2 (Deafening Silence limit; cascade blocked), kld madcap x2 (one test), mh2 inevitable_betrayal decline. Focused tests pass; fmt applied. `scripts/rulings_census.py --set ... ` printed "no built cards in scope" — rebuild extension / check its flags, then re-run `--dump-missing` to confirm 0 missing. Still owed: oracle_rulings + mechanic_rulings rules tests, `--test catalog`, `--test observability`, judge_qa_census check, Python tests, clippy, coverage.py --batch.

## Pass 19 (handoff checks)
Extension rebuilt; `rulings_census.py` (no `--set`, live) = 0 missing, 0 stale. Fixed: stray `existing_tests` stub fields in mh2/mid ledger rows, tle pinned count 294→298 (reprints), judge_qa 4302#q1 row + Commandeer/Mana Drain witness. Passing: rules_tests rulings_ledger+cr_citations, catalog, observability, coverage.py batch report (22/22 ready), judge_qa_census check. Deferred: Python pytest (no pytest in venv), full clippy sweep (test-target warnings pre-existing, none in csp.rs).

## Compression after 31bff3633

Only bok.rs and csp.rs test bodies and helpers changed. All witness names retained. The 22 Oracle IDs in the brief match batch.tsv and the added printings exactly. Each slice now lists both IDs. Rechecked coverage.py report --batch .lf/scratch/batch.tsv (22/22, no problems), focused a_c (19/19, both locks, one build job, two test threads), rustfmt on both files and git diff --check. The first Commandeer assertion checked exile before the second selection and failed. Checking after both selections passes. Catalog, engine, protocol, ledgers and consumers unchanged since the recorded pass 3 checks.

## card-perf — optimize (c911994bc plus e6dc92e61 benchmark recipes)

mini-heart, release, sccache, both locks in order as above, one build job per 16 GiB host and Task instruction. No engine edits. Merge base with origin/main is 0d8c52757. Built the base from git archive of managym and content (first attempt omitted the included setups.json, corrected before measuring). Same workspace defaults on both builds, no benchmark feature for bench_steps or bench_search. /usr/bin/time -l on the example binaries. Shared host timing is descriptive only, use Engine Budget for paired Linux timing.

| Default workload | Base retired | Branch retired | Change | Base / branch seconds |
|---|---:|---:|---:|---:|
| bench_steps | 27,335,453,864 | 27,416,033,044 | +0.295% | 3.352 / 7.889 |
| bench_search | 307,349,477,700 | 307,379,184,505 | +0.010% | 37.658 / 37.846 |

Compared every non-time JSON field. Steps 512 games, 119452 steps, no caps, digest 143573614047661880. Search seeds 1/2/3 match 315857608085864485, 4742163620004439216, 17561986124750677614 respectively, including identical score hashes, simulation counts and action counts. Small positive instruction deltas alone do not establish a recurring hook. No demonstrated CR type size cost or proposed conflation. CouldProduce runs on its symbol, group pruning iterates an empty vector absent multi-play groups. Check the extra Each branch predicate scan in layers.rs and chosen_alternative checks in play.rs if ordinary profiles attribute cost there.

Reproduce with cargo run --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- break-ice shoal-pitch commandeer-pitch kozilek-spawn march-grants rebuke-improvise ritual-splice --layers actions,step:cast,step:choice,step:resolve,observe under the locks. Repeat with --allocations. 207 rows, identical work and digest 8462f99aac5c23d308f143bafd8192e579e9606166f6bad7b391cf4b32a1945d. Initial probes missed the second March and Rebuke because of payment choices. Single-color funding for March and a separate Island for Rebuke reached the intended decisions. The first run also skipped resolution timings until the checkpoints used the harness's resolution label. Final runs cover all seven.

| State and checkpoint | Median µs 4/8/16 (splice 2/3/4) | Allocations |
|---|---|---|
| break-ice targets actions | 1.8/4.4/8.5 | 18/65/125 |
| break-ice overload resolve | 26.9/32.4/44.7 | 99/177/290 |
| shoal-pitch response cast | 22.9/29.5/35.6 | 135/204/231 |
| commandeer-pitch first choice | 17.1/18.7/22.5 | 207/229/274 |
| commandeer-pitch second choice | 36.5/39.5/51.8 | 282/300/331 |
| commandeer-pitch retarget choice | 22.5/27.7/53.2 | 225/245/285 |
| kozilek-spawn cast | 13.6/15.8/20.5 | 53/70/103 |
| kozilek-spawn resolve | 31.5/37.2/56.8 | 150/229/367 |
| march-grants priority cast | 41.5/78.8/191.2 | 544/1335/3763 |
| march-grants one cast | 37.9/56.7/138.1 | 316/842/2533 |
| march-grants two actions | 8.9/16.2/33.0 | 4/5/7 |
| rebuke-improvise response cast | 22.2/25.5/31.8 | 133/172/234 |
| rebuke-improvise payment choice | 15.8/19.9/26.4 | 118/157/217 |
| ritual-splice splice choice | 10.9/11.3/12.1 | 51/63/75 |

Extended break-ice commandeer-pitch march-grants --sizes 8,16,32 with same layers except observe. Timing and allocation digest f39216628507df9d1e36aa25e11acac00908a5d5b7a86f52cb4923c80237694c. Raw JSON lines in .lf/scratch/perf/{time,alloc,large,large--allocations}.out. Rustfmt and git diff --check passed.

## engine-measure — e6dc92e61

Reused the paired card-perf binaries and /usr/bin/time -l results above (0d8c52757 vs e6dc92e61, workspace defaults, no benchmark feature). Reran both candidate binaries under sample at 1 ms for up to six seconds. All non-time fields match base and first candidate, including the four digests and three score hashes. Shared mini-heart timing varies even for the same steps binary (7.889 s then 3.746 s elapsed). Use retired instructions above for comparison. Profiles include startup and may cover only a prefix. Steps showed 202 of 2692 main-thread samples directly in Observation::permanent_data and 175 in memmove. Search showed 234 of 4458 in memmove, 149 in priority_actions and 106 in advance_event_batch. No ordinary sample isolated a new hook worth changing. Keep the existing engine-performance scope for shared observation, copy and priority costs.

Repeated the seven-state cargo run above after diagnostics. Same 207 rows and digest. Scratch perf/profile, diagnose and tests record commands. Only for attribution, a temporary benchmark build varied one input at a time and took 31-sample medians. Separate sample profiles repeated the same checkpoints (1800 March, 4500 Ice), including forks and setup in the profile. These are benchmark-feature diagnostics. Compare digests on unchanged inputs only. Both benchmark sources restored. Both native locks and one build job throughout.

Slice 1 done in 3f0564d5a — one eligible hand count per independent X menu, debug price comparison and 16/16 neo::march_of_ tests passed. Against e6dc92e61, size 32 priority/one cast 542/391 → 98/82 µs and 11863/8350 → 741/628 allocations. Both state sets matched all work and digests with and without allocations. Ordinary steps/search retired 27,305,463,748 (−0.40%) / 308,126,016,252 (+0.24%) with identical non-time results. Same locks and settings, scratch perf/marchbench and compare_march.py. Original profile in perf/measurement.md. Next measure Break the Ice against this commit.

Pass 2 done in 7b1b54296 and 7870300e6 — hand mana excludes both March shortcuts, and completed indirect queries are shared per target list. Debug March 17/17 and Break the Ice 6/6, release Spirit Guide 1/1, focused rustfmt and diff checks passed. See perf/pass2.md for results and the discarded inline experiment. Search instructions +0.52% vs e6dc92e61 despite low contention, check Engine Budget.

### engine-performance-review — pass 2 (against `7870300e6`) — `advance`

- **Both pass-1 items verified clean (no semantic regressions):**
  - **Slice 1 (`7b1b54296` + `3f0564d5a`):** `has_hand_mana(player, excluded)` in `managym/src/flow/mana/hand.rs` is allocation-free on hands without `ActivationZone::Hand` abilities or card-ability grants and is a strict superset of `hand_mana`/`spell_hand_mana`. Gating `additional_count_bounds.only_reduces_mana` and `independent_hand_exiles` on `!has_hand_mana` closes both the Slice 1 and pre-existing hand-mana double-counting gaps; `independent_hand_exiles` also excludes routes, alternatives, additional costs, announced costs, modal spells, non-type-line/color predicates, and observed cast moves. `cargo fmt --all -- --check`, `git diff --check 0d8c52757..HEAD`, and debug tests `neo::march_of_` (17/17, incl. `march_of_reckless_joy_cannot_exile_a_spirit_guide_for_both_mana_and_reduction` with active `debug_assert_eq!`) and `mh2::break_the_ice` (6/6, incl. `reflecting_pool_cycles_follow_only_their_controllers_current_lands`) all pass. `march-grants` `priority`/`one` `step:cast` at N=8/16/32 holds at `38.9/53.4/113.6 µs` (4.8× faster at 32; `11863 → 741` allocs, 16×) and `29.9/46.2/90.7 µs` (4.3× at 32; `8350 → 628` allocs, 13.3×).
  - **Slice 2 (`7870300e6`):** `IndirectMana` on `TargetLookups` shares only completed `only_type_line_and_colors()` queries keyed by `(frame.actor, predicate)` (verified strictly source-independent in `PredicateDomain`), keeps direct outputs local to each candidate permanent, and skips already-queued cycle re-scans via `seeded` without caching partial cycles. Mixed `break-ice` `targets actions` at N=16/32/64 dropped from `8.79/22.83/84.67 µs` to `4.92/8.79/16.83 µs` (5.0× at 64; fresh review run `3.50/5.13/8.79/16.29 µs` at 8/16/32/64, strictly linear) and `125/255/552 → 80/136/253` allocs (2.2× at 64); direct Wastes control held flat (`3.54/6.46/12.67 → 3.58/6.54/12.88 µs`, identical `52/101/203` allocs). All 207 seven-state rows (`8462f99aac5c23d308f143bafd8192e579e9606166f6bad7b391cf4b32a1945d`), 69 extended rows (`f39216628507df9d1e36aa25e11acac00908a5d5b7a86f52cb4923c80237694c`), and mixed/direct controls (`0f3d6159...`, `65150693...`) match every `work` field and digest.
- **Uninstrumented release `bench_steps`/`bench_search` independently verified at `HEAD` (`7870300e6`, rebuilt after pass 2's reverted `inline.patch`):**
  - `bench_steps`: `27,359,086,805` retired instructions (`55` involuntary ctx switches, `3.031 s`, `39,408.3 steps/s`, `9.51B` cycles, matching digest `143573614047661880`) — **−0.21% vs `e6dc92e61`** (`27,416,033,044`), **+0.09% vs merge base `0d8c52757`** (`27,335,453,864`, −5.6% cycles).
  - `bench_search`: `309,087,973,395` retired instructions (`308,988,954,864` with `439` ctx switches in `ice/head-search`; all 3 seed digests and `score_digest_blake3` hashes identical) — **+0.52%–+0.56% vs `e6dc92e61`** (`307,379,184,505`), **+0.53%–+0.57% vs `0d8c52757`** (`307,349,477,700`). A 6 s `sample` of `HEAD`'s `bench_search` (`4,456` main-thread samples vs `e6dc92e61`'s `4,458`) showed no single new hot hook (`TargetLookups` drop: `1/4456` samples; top stacks remain global pre-existing `_platform_memmove`, `priority_actions`, `advance_event_batch`, `evaluate_board`), and pass 2's `inline.patch` removing `Vec` from `TargetLookups` retired more (`309.19B` / `27.43B`), indicating cross-module codegen/layout drift rather than a hot regression. Paired Linux `Engine Budget` in CI remains the acceptance gate.
- **Ruled out (no worthwhile headroom remaining on this `card-perf` branch):**
  - Overload `break-ice` `resolution step:resolve` at N=8/16/32/64 measured `35.25/43.88/70.83/143.42 µs` and `175/286/498/938` allocations (linear allocs; `seeded` already avoids inner cycle re-scans, and outer pool re-scans are small next to destroying 39 lands + rebuilding `LayerBoard`, so threading `IndirectMana` through `EachSelector` is not worth the complexity).
  - Pre-existing `Commandeer` `retarget` `step:choice` (`flow/retarget.rs`) and global `bench_steps`/`bench_search` hotspots (`Observation::permanent_data`, `memmove`, `priority_actions`, `advance_event_batch`, `evaluate_board`) stay as `engine-performance` follow-ups below; sparse `shoal-pitch`, `march-grants` grant storage, `kozilek-spawn`, `rebuke-improvise`, and `ritual-splice` all scale linearly.

### engine-performance follow-up (recorded here under the Task's no additional Work constraint)

Commandeer retarget step:choice 27.0/49.3/168.1 µs at 8/16/32 while allocations 243/283/341. Pitch payments grew much more slowly. Unchanged flow/retarget.rs checks candidate completions against other slots. Profile retarget_offer and completes with the same Kozilek graveyard assignment and a fixed pitch hand. Require identical ordered legal swaps, keep/decline, distinctness, inherited illegal targets and digest with reduced repeated comparisons. Keep general retarget rewrites outside the card branch. For March separate the shared pre-existing AnyNumber solver from costs specific to these new cards before expanding scope.
