
- **Frozen RL Scene separates all five roles** (kNN-5 purity: ramp `96%`, removal `92%`, sweeper `87%`, trick `82%`, cantrip `79%`) on cards it never saw. RL self-play gives it a strong functional card encoder as a byproduct. It reaches that rank with `125` effective dimensions; JEPA uses `235`, which mostly spreads out noise.
- **JEPA did not collapse (VICReg worked), but it learned the wrong neighbourhoods.** Masked-deck co-occurrence groups cards by color and archetype: a red burn spell sits next to a red combat trick (silhouette `+0.02`). The dynamics objective moved it the right way (cantrip `49%` vs `35%`, trick `52%` vs `43%`, Standard F1 `52.9%` vs `46.2%`), but it stays about 21 F1 points behind RL Scene.
- **`deck_stats` sees mana, not rules text**: ramp `97.6%`, sweeper `30%`, trick `12%`.
- Role labels come from rules text, so an encoder that reads rules tokens has a head start. That favors RL Scene and JEPA over `deck_stats`, but it does not explain RL Scene's margin over JEPA, since both read the same tokens.

## Why

The two winners split along what each task rewards. E0 belief and swap ranking reward set-invariant structure — colors, types, curve, mana sources — learned from only three to five sets. A 21-number bottleneck carries exactly that structure and leaves no room to overfit. Wide neural embeddings behind a trainable projection carry far more, and with this little training data the extra capacity goes into fitting the source sets (FRA is the visible casualty). Role coherence rewards knowing what a card does. Only RL training, with credit assigned through real stack, combat and resource outcomes, learned that well. Co-occurrence JEPA learns which cards get drafted together, a different and weaker signal for function.

The original bet was that pretrained, low-bias card knowledge would replace hand-made features. That holds for card *function* (Probe 3). It does not yet hold for deck *belief* at E0's data scale. That tension is real and unresolved. The evidence says the next step is to combine the two, not to choose one.

## Recommendation

1. **Promote `deck_stats + colored_sources` as `OpponentDeckHypothesizer`'s card features (deferred to its own PR).** It is the clear E0 winner: all folds, both seeds, tight CIs, and better basic lands. Promotion changes the hypothesizer's serialized `card_encoder.*` checkpoint keys and its callers. That is a checkpoint-format change, so it does not belong in a report PR.
2. **Keep the dot-product readout; do not adopt card-file cross-attention.**
3. **Drop offline Card-JEPA.** RL Scene already gives a much better functional encoder as a byproduct of training.
4. **Best-guess next test: `deck_stats` concatenated with a low-rank, heavily regularized projection of frozen RL Scene** (for example a PCA to 8–16 dimensions with dropout), on E0 and Probe 2. That keeps the bottleneck that made `deck_stats` transfer and adds the role knowledge it lacks: sweepers, tricks, cantrips.

**Revisit**
- Cross-attention, once E0 trains on 10 or more Limited sets, when card-to-card synergy has enough data to generalize.
- JEPA only with millions of neural self-play trajectories and an action-effect objective, not deck co-occurrence over 4k heuristic games.
- Frozen RL Scene alone in the hypothesizer, if a bottlenecked projection removes the FRA collapse.

