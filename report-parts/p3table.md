Excluding every card printed in either the 9-set RL or 5-set JEPA training sets leaves `270` unambiguous role-labeled unseen cards (`126` Standard, `160` Cube, `16` overlap) across `removal`, `ramp`, `sweeper`, `cantrip`, and `trick`:

| Representation | Eff. Rank | Dim Std Min | Dead % | All kNN-1 | All kNN-5 `(s0/s1)` | All Macro-F1 `(s0/s1)` | Cosine Sil. | Standard F1 | Cube F1 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `deck-stats+sources` *(21D)* | 16.6 | 0.000 | 4.8% | 74.4% | 84.1% (`84.1 / 84.1`) | 60.2% (`60.2 / 60.2`) | +0.127 | 41.7% | 49.2% |
| **`frozen-rl-scene`** *(384D)* | **125.3** | **0.438** | **0.0%** | **94.4%** | **93.7%** (`93.7 / 93.7`) | **88.2%** (`88.2 / 88.2`) | **+0.213** | **84.0%** | **90.2%** |
| `deck-jepa` *(256D)* | 235.1 | 0.905 | 0.0% | 78.3% | 84.1% (`84.8 / 83.3`) | 67.7% (`69.1 / 66.3`) | +0.021 | 46.2% | 63.4% |
