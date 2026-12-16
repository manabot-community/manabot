
- Pass 17: the 701.44c "explorer left / changed controller" witness is covered by `a_map_whose_target_left_the_battlefield_does_not_explore` (lci.rs); Map targets "creature you control" so a controller change makes the target illegal, the same path. No separate witness added.
- Compress pass assumes the existing child frame is sufficient for Explore. Keep the catalog's single-explorer choices and existing APNAP order. No new ordering decision for hypothetical cards in this batch.
- Card perf uses the synced Workspace base b9700ccbfd (also the merge base with origin/main). The original stress plan's ee2a5f3089 predates the intervening main merges.
- Card perf changed only ignored notes under .lf/scratch and no tracked workflow files. The extra workflow check (uv run --no-sync python scripts/check_loopflow_workflows.py) stopped at lf list skill --json, unsupported by the installed lf 0.16.1. Benchmark validation completed independently.
