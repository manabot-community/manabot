
- **`deck_stats` per-card sets rank best, but the probe is small.** With 60 informative swaps, `66.7%` has a 95% interval of about `[54%, 77%]`, and frozen RL Scene's `60.8%` is about `[48%, 72%]`. Only the JEPA arms are clearly bad. Their Spearman `ρ` is at or below zero, and their seeds disagree.
- **No ranker beats keeping the human deck.** Always preferring the trophy list scores `73.3%` sign accuracy (44/60), and every model's exp. win gain is negative. That makes Probe 2 a relative comparison between representations. None of them is a usable deckbuilding signal yet.
- The per-card `deck_stats` set model beats the same features averaged into one deck vector (`+5.0 pp` overall, `+14.7 pp` on unseen DFT), a hint that per-card attention helps even over simple features.

