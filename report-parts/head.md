# Card Representations for Opponent Deck Belief: Frozen RL Scene, Card-JEPA, and `deck_stats`

**A frozen RL Scene card encoder does not help `OpponentDeckHypothesizer` on the E0 zero-shot benchmark, card-file cross-attention adds nothing over dot product, and offline Card-JEPA pretraining loses everywhere.** The representation that did help was the cheapest one: 21 hand-built numbers per card (`deck_stats` plus colored mana sources). It closed `64.3%` of the E0 zero-shot gap against `44.7%` for the scratch `color-bridge` encoder, and it was better on all four held-out sets in both seeds. The frozen RL Scene encoder still knows the most about what cards *do*: on 270 never-seen Standard and Cube cards it groups removal, ramp, sweepers, cantrips and tricks at `88.2%` Macro-F1, against `60–68%` for everything else. Neither strength carries over to the other task. The whole study cost about `$4.24` of a `$15` cap.

| E0 four-fold mean, 2 seeds | Gap closed (`format` = 0%, in-set `target-native` = 100%) |
| --- | ---: |
| `deck_stats + colored_sources` (21D, no training) | **64.3%** |
| scratch `color-bridge` (E0 baseline) | 44.7% |
| frozen RL Scene `encode_card_rules` (384D) | 39.7% |
| Deck-JEPA / Deck+Dynamics-JEPA (256D) | 28.0% / 26.3% |

## Question

MTG-792 asked whether `OpponentDeckHypothesizer` should drop two things: its from-scratch `SemanticCardEncoder`, which E0 trains on only ~850 cards from three sets, and its hand-made deck features. The proposed replacements were card embeddings learned elsewhere, plus a cross-attention readout from revealed cards onto the format's legal card file. The bet was a low-inductive-bias one, that general card knowledge transfers zero-shot better than hand-made features. We tested two sources of pretrained card knowledge. One was the frozen card encoder of the consolidated 9-set RL Scene champion. The other was an offline Card-JEPA trained on five other Limited sets, which saw none of the E0 or unseen sets. Hand-built `deck_stats` served as the cheap control. Every representation is zero-card-ID: cards enter only through their rules tokens or derived features.

