Permutation-invariant `CardSetModel(e_c)` rankers (and a 20D `deck_stats+sources` MLP baseline) were trained strictly on 5-set (`FIN, SPM, SOS, HOB, TMT`) trophy-vs-swap pairs and evaluated zero-shot on the 72 held-out swaps:

| Model (`CardSetModel` unless noted) | All 72 Sign Acc `mean (s0/s1)` | Ensemble Acc | Clear Margin `mean (ens)` | Spearman `ρ` `mean (ens)` | On-Color Acc `mean (ens)` | Unseen `DFT` Acc `mean (ens)` | Exp. Win Gain (ens) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `deck-stats+sources-mlp` *(20D deck MLP)* | 61.7% (`65.0 / 58.3`) | 61.7% | 65.2% (`65.2%`) | **+0.221** (`+0.215`) | 55.6% (`55.6%`) | 55.9% (`58.8%`) | -1.17 pp |
| **`deck-stats+sources`** *(21D per-card set)* | **66.7%** (`65.0 / 68.3`) | **68.3%** | **70.7%** (`69.6%`) | +0.208 (`+0.207`) | **62.2%** (`64.4%`) | **70.6%** (`70.6%`) | **-0.69 pp** |
| `frozen-rl-scene` *(384D)* | 60.8% (`63.3 / 58.3`) | 63.3% | 63.0% (`65.2%`) | +0.103 (`+0.139`) | 58.9% (`64.4%`) | 58.8% (`47.1%`) | -1.39 pp |
| `deck-jepa` *(256D)* | 58.3% (`60.0 / 56.7`) | 51.7% | 55.4% (`43.5%`) | -0.033 (`-0.085`) | 61.1% (`53.3%`) | 61.8% (`52.9%`) | -2.95 pp |
| `deck+dynamics-jepa` *(256D)* | 53.3% (`50.0 / 56.7`) | 63.3% | 51.1% (`65.2%`) | -0.062 (`-0.053`) | 51.1% (`60.0%`) | 55.9% (`58.8%`) | -1.35 pp |
