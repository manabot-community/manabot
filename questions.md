# Assumptions & passed-over alternatives (`0ae3cc`)

1. **Hand-exile payment timing (`CostComponent::ExileFromHand` reservation vs eager move)**
   - **Chosen:** Upgrade `CostComponent::ExileFromHand` to `{ predicate: Box<CardPredicate>, remaining: u8, toward: Toward }`, reserve chosen hand cards on `payment.receipt` during `pay_with_object`, execute all reserved hand exiles simultaneously via `ProposedEvent::ZoneMove` in `chosen_card_events` / `announced_cost_batch` at `complete_announced_payment` (CR 601.2h), and rebind `How::Exiled` receipt entries to arrival `ObjectId`s in `commit_spell_payment`.
   - **Passed over:** Keeping eager `move_appearance` per pick in `pay_with_object`. That would prematurely reveal and exile card #1 before card #2 or CR 601.2g manual mana abilities, bypass replacement effects on moving from hand to exile, and make partial payment rollback harder to reason about.

2. **Announcement step placement & trivial folding (`PendingChoice::AnnounceAdditionalCount`)**
   - **Chosen:** Announce the optional exile count via a dedicated `PendingChoice::AnnounceAdditionalCount` at the start of `begin_mode_selection` (after `AnnounceX`, `CastCostChoice`, and `Splice`, before `EmergeSacrifice` / `HarmonizeTap` / `AdditionalCost` / `AnnounceHybrid` / `SpellMode` / `ChooseTargets` / `Pay`), folding single-option counts (`options.len() == 1`, e.g., 0 eligible cards in hand or forced max exile) directly like `HarmonizeTap` and `EmergeSacrifice`.
   - **Passed over:** Overloading `AnnounceX` (cannot represent spells with both `{X}` and an independent variable count like the NEO March cycle) or announcing the exile count before `AnnounceX` (would prevent pruning unpayable counts against the announced X).

3. **Cost floor test scope**
   - **Chosen:** Test cost increases (`Thalia, Guardian of Thraben`, `+{1}`), floored reductions (`CostModification::reduce_with_floor`), and the colored mana floor (`{W}`/`{B}`) using the existing `CostModification` vocabulary.
   - **Passed over:** Speculatively adding a Trinisphere-style global minimum-total-cost static outside the task scope.

4. **Shape of the March cost in card data (irreversible once shipped: card tokens and catalog fields are append-only on 0.4.x)**
   - **Chosen (concept review):** compose. `AdditionalCost::AnyNumber(PaymentCost)` holds the existing `ExileFromHand` payment; the discount is the card's own `CostModification(This, Reduce)` reading a new `EffectValue::TimesAdditionalCostPaid`. Two printed sentences, two existing concepts, one appended count read.
   - **Passed over:** `AdditionalCost::ExileFromHandDiscount { predicate, generic_reduction }` with its own pricing stage. It fuses a cost, a count and a reduction into a variant only the March cycle can use, and gives the reduction a second ordering rule beside the one every self-reducing spell already follows.
   - **For a person:** the names `AnyNumber` and `TimesAdditionalCostPaid` become catalog vocabulary when this merges. Rename before merge if they read wrong.

5. **Replicate keeps announcing through `AnnounceX`**
   - **Chosen:** leave Replicate alone in this Task; make the new count choice slot-addressed so it can move later.
   - **Why not now:** it changes the serialized pending choice for shipped replicate cards on the 0.4.x line.

6. Printed exiles also record battlefield departures. Use Toward::HandExile during reservation and convert to Printed at commit, preserving the identity of permanent costs. Alternative pitch retains Toward::Alternative throughout. Split out this payment slice before adding the March catalog vocabulary.

7. Enforce one AnyNumber hand-exile payment per face in the catalog. Probe counts linearly for any alternative or multiple additional costs because those costs may compete for cards. Ordinary March casts use one maximum probe and binary search for the menu.
8. Use the extension installer with maturin in debug mode for fixture refresh because implement excludes release builds.

9. **`Toward::HandExile` (irreversible once shipped: append-only token on 0.4.x)**
   - **Built:** reserved printed hand exiles carry `Toward::HandExile` and are rewritten to `Toward::Printed` at commit.
   - **For a person, before merge:** keep the marker after commit like `Toward::GraveyardExile`, remove the variant and tell reserved cards by zone, or ship as built. The Marches play the same in all three.

10. Keep the HandExile reservation marker and existing commit semantics for this behavior-preserving pass. Merge after compound costs expand so all matching adjacent components still share the remaining count. Use the Task's one-job limit on mini and cached uv dependencies for the empty checkout venv.
