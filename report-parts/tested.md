## What We Tested

We compared four zero-card-ID card representations on identical frozen splits, two end-to-end seeds (`79201` / `79202` paired with E0 optimizer seeds `0` / `1`), and three cross-context probes:

| Representation | Input & Training Signal | Dim | Seen Sets During Pretraining |
| --- | --- | ---: | --- |
| **`deck_stats + colored_sources`** *(cheap heuristic control)* | Track 6 13D `deck_stats.summarize` + explicit 6D WUBRGC mana sources + basic/fixing flags | 21 (card) / 20 (deck) | None (deterministic rules parser) |
| **`frozen-rl-scene`** *(RL-pretrained control)* | Frozen `BoardEncoder.encode_card_rules` from consolidated 9-set Scene champion (`big_scene_9set_jace_r2/jace-geometric-fast@40902` u2500-ema) | 384 | `FDN, VOW, FRA, TLA, FIN, TMT, MSH, HOB, SPM` |
| **`deck-jepa`** *(trial 1)* | Masked-deck JEPA over `CatalogTokens`: rotary QK-RMSNorm SwiGLU Transformer (`W256`, `4` heads, `P4`) + 2-layer Set Transformer context + slot-prompted EMA target predictor + VICReg | 256 | `FIN, SPM, SOS, HOB, TMT` *(38,250 train pools; strictly disjoint from all E0 & unseen sets)* |
| **`deck+dynamics-jepa`** *(trial 2)* | Adds Play-Dynamics JEPA over ~133k transitions from 4,000 sealed heuristic games (`FIN, SPM, SOS, HOB, TMT`, zero human decklists) predicting post-resolution/EOT board latents | 256 | `FIN, SPM, SOS, HOB, TMT` *(zero E0 sets, zero unseen sets, zero MSH)* |

