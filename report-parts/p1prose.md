
## Results

### Probe 1: E0 cross-set deck belief (`4,171` held-out pools, 4 folds × 2 seeds)

Each frozen representation replaced the scratch `SemanticCardEncoder` behind a trainable projection. Each one was tested with the default dot-product readout (`-dot`) and with cross-attention from revealed cards onto the legal card file (`-xattn`), at `REVEAL_COUNTS = (0, 4, 8, 12, 16, 20, 28)` with 8 permutations. Lower IWAE (nats/draw) is better. The paired CIs come from a bootstrap over pools.

