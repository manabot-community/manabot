
### Probe 2: held-out one-card-swap ranking (`72` swaps, `4,608` games)

This probe asks whether a representation can tell which of two near-identical decks wins more. We built 72 legal one-card swaps of human trophy decks, 24 each from TLA, FDN and the never-seen DFT. Each swap replaces one card with an unused sideboard card; 54 swaps are on-color and 18 off-color. The frozen 9-set champion piloted every base and swapped deck against 16 held-out opponents in both seats: 32 games per variant and 4,608 games in total, run locally on MLX with 0 failures. On average a swap cost `5.4 pp` of win rate (std `9.3 pp`). Of the 60 swaps whose win rate moved, the human list won 44.

`CardSetModel(e_c)` rankers, plus a deck-level 20D `deck_stats` MLP, were trained only on trophy-vs-swap pairs from five other sets and scored zero-shot. Sign accuracy is computed over the 60 swaps that moved. "Exp. win gain" is the mean win-rate change from making exactly the swaps the model prefers.

