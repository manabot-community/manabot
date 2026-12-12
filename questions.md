
- Replayed the single historical failure locally using the retained decks, seed, and action indices. The log showed one isolated failure and an advancing training run, so no rollback or hosted training rerun was needed.
- The checked-in fixture preserves the game inputs. The raw R2 line and diagnostic logs stay in scratch.
- The original action tape ends at the captured failure. To verify a complete game after replay, the local smoke passes priority whenever offered and takes the first legal offer at other decisions.
