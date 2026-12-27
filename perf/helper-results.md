## Simultaneous entry verification on mini-heart

The old test result was [(2,2),(3,3),(4,4)]. All three Rats now enter as 4/4, including after cold restore. The actual commit boundary is advance_event_batch after refresh_control and record_entering_blockers. No main replay fixture or hash version changed.

Use compare-helper.py from this directory to check the seven paired 16/32/64 runs against rats0–6 and both default logs against 27fa9e8f3. Both shared locks, sccache, one job for builds, unlocked timed executions. Default package selection. The first inline trial (batch-*) measured +0.55% instructions on steps (+0.64% on a paired repeat), so retained a separate helper (helper-*). The single profiling sweep finished before sample collected a stack. Repeated the sizes 4 through 64 five times in one invocation.

- lilypad-rats resolution median µs 85.041 / 213.042 / 660.416 → 53.334 / 86.916 / 167.083. Growth 7.77× → 3.13×. All seven runs built 1/1/1 boards vs 16/32/64. vren-rats 47.375 / 90.917 / 139.334 and 1/1/1. Profile helper.sample showed 26 of 57 resolve_top_of_stack samples under snapshot_permanent → layer_board, down from 28 of 33. One board remains a significant cost.
- Combined fixture digest d403383a75ca3901c8670b0b2da1d638bbe3fac78b14c74731f2cbb2df1df536 → bfaaa05484b96481b5f1a53fd4526e17d35f04e257846de3efc6f6d035e45b1d in both fixed variants. This corrects the branch-only entry facts. No digest exclusions.
- Default steps 25,849,006,299 instructions (+0.007%), 512 games / 119452 steps / 0 caps, digest 143573614047661880. Search 275,597,492,726 (+0.0878%), all action counts, simulations, caps (zero), three seed and BLAKE3 score digests matched. Prior branch +0.035% and +0.085%. No global speedup claimed.
