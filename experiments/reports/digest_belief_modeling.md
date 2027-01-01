# Closed-Decklist Deck & Hand Belief Digest

Real Magic Limited is played **closed-decklist**: you never see your opponent's full 40-card deck, only the cards they play, discard, or reveal as the game unfolds. Before search can work reliably in closed-decklist games, Manabot needs two belief models: one that infers what else is in the opponent's deck, and one that infers what is currently in their hidden hand given the lines they chose to play. Three studies in late November and early December 2026 built and tested both layers.

## What this batch settled

| Study | Verdict | Key evidence |
| --- | --- | --- |
| **Live-gameplay deck belief (`deck_belief`)** | **Kept (opt-in)** | Co-training `OpponentDeckHypothesizer` on live closed-decklist self-play beat full-corpus `EM (64)` by **0.0754 NLL** on held-out `w64` TLA games and improved **all 21 reveal-by-surface cells**, using zero external decklist corpus. |
| **Conditional hand belief (`hand_belief`)** | **Kept (opt-in)** | Predicting hidden hands from viewer-safe gameplay observations beat physical-deal priors by **0.2367 nats/card** and within-K shuffled context by **0.0138 nats/card**, with signal concentrated after turn 6 (`$0` local CPU). |
| **Zero-shot cross-set deck belief (`cross_set_deck_belief`)** | **Exploratory / Kept** | Evaluated zero-shot format × archetype deck completion across FDN, VOW, FRA, and TLA held-out folds (order-averaged IWAE and archetype readouts), mapping where set-specific card co-occurrence stops transferring and where shared archetype structure carries over. |
| **Zero-shot card representations (`zero_shot_card_repr`)** | **Deferred** | 21D deck stats plus a frozen source-fit PCA-12 slice of the RL Scene encoder closed **69.2%** of the E0 gap vs **64.2%** for 21D alone (8/8 fold × seed wins) and tied on `DFT`, a set the RL encoder never played. Purely learned WUBRG InfoNCE encoders did not match 21D. |

## Beyond the numbers: where belief signal actually lives in Magic

- **Turn 1–5 vs. Turn 6+:** Early in a Limited game, almost any unplayed card in the opponent's deck could plausibly still be in hand. Conditional hand belief shines **after turn 6**, when holding cards back through multiple open-mana phases strongly signals situational instants, combat tricks, removal, or lands rather than proactive creatures.
- **Live gameplay context beats static decklists:** Even against a strong 64-component EM mixture fit on the full trophy corpus, the live-trained hypothesizer won every single reveal bucket because *which* cards an opponent chose to play or hold back carries information that an unordered set of seen cards misses.

## Recommendations going forward

1. **Wire `OpponentDeckHypothesizer` + conditional hand belief into loose-beta flat mirror search** (`digest_search`) so we can measure whether better closed-decklist worlds translate into real win-rate gains on held-out TLA deals.
2. **Feed the hypothesizer `hybrid-21d-rl-pca12` card features** (`zero_shot_card_repr`). RL Scene features help on sets the policy has played and break even on new ones. Purely learned card-text encoders are not yet competitive.
