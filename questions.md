
- Pass 17: the 701.44c "explorer left / changed controller" witness is covered by `a_map_whose_target_left_the_battlefield_does_not_explore` (lci.rs); Map targets "creature you control" so a controller change makes the target illegal, the same path. No separate witness added.
- Compress pass assumes the existing child frame is sufficient for Explore. Keep the catalog's single-explorer choices and existing APNAP order. No new ordering decision for hypothetical cards in this batch.
