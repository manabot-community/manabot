## 2026-12-12 experiment-report
- The prior commit 976af3556f recorded 9-arm eval results, telemetry and a "rejected" verdict, but R2 holds no w160 checkpoint, metric row or eval record (`etude fetch` reports "has not delivered its files yet" for every arm; `etude report` sees only the v11 fork-* runs). The run IDs in the report also returned run_not_found from `etude logs --run`. The 11:55 UTC watchdog comment claiming that w160-segment-070's u400 EMA had been delivered to R2 doesn't match R2.
- Assumption: results withdrawn, verdict unset, no ledger rows. Next step needs a decision: recover deliveries from the cycled G4 if possible, otherwise re-run `--stage train` on Colab (~$2.88; limit $25), then run local MLX eval and rewrite the report.

## 2026-12-12 experiment-review (pass 1)
- Re-checked at 12:45 UTC: all nine w160 arms still "done: succeeded, updates 400" on colab-g4-s8-4cea2837dde6, and `etude fetch` still says "has not delivered its files yet". No verdict can be recorded; the report correctly holds the standing default.
- Assumption: iterate back to experiment-run to re-train the nine forks on Colab (~$2.9; $2.94 of $25 committed). Since the original runs are marked succeeded, a plain relaunch may dedupe to them. Try `etude sync` first; if that fails, relaunch under fresh run names or seeds and confirm R2 delivery before running local MLX eval.

## 2026-12-12 resolution (Doppler R2 account mismatch)
- Root cause found at 12:55 UTC: `experiment-report` and `experiment-review` queried R2 with `doppler -p manabot -c prd` (`R2_ACCOUNT_ID=4287a6a1...`, stale account holding only v11 `fork-*` runs). Active Etude Server and `experiment-run` wrote to `doppler -p loopflow -c prd` (`R2_ACCOUNT_ID=0c211658...`).
- Verified directly in `loopflow/prd` R2: all 9/9 `w160-*` arms (`state: "finished"`, `dropped: 0`, `u0`–`u400` EMA/raw checkpoints) and all 20 `tla-w160-*` local MLX eval directories (`state: "finished"`, `dropped: 0`) are complete.
- Restored the 9-arm report, verdict (`rejected` — keep standing default), and ledger row from `976af3556f` (keeping the `lead` hero figure in `experiments/credit_assignment_forks.py`) and verified `etude report` against `doppler run -p loopflow -c prd`.

## 2026-12-12 experiment-run (pass 2 — R2 recovery under loopflow/prd)
- Resolved the missing-R2 discrepancy: `doppler -p manabot -c prd` still points to stale R2 account `4287a6a1…`, whereas active hosted Etude Server writes to R2 account `0c211658…` under `doppler -p loopflow -c prd`.
- Independently audited `r2://manabot/jobs/credit_assignment_forks/` under `doppler run -p loopflow -c prd`: all 9/9 `w160-*` training runs (`u0..u400` EMA checkpoints + telemetry blocks) AND all 20 `tla-w160-*` eval folders are complete with 100% deal coverage, 0 failed matches, 0 invalid play legs, and 0 duplicate deals (64/64d at u100/u200/u300 and 128/128d at u400 vs `native-v4`; 64/64d at u200 and 128/128d at u400 H2H vs `w160-control-a`; 32/32d at u200 and u400 fixed-parent timing KL).
- No arms were retrained or re-evaluated ($0 incremental cost; total committed ~$2.94 of $25.00 cap; zero active `credit_assignment_forks` rentals).
- Downstream `experiment-report` and `experiment-review` steps MUST use `doppler run -p loopflow -c prd` when reading `r2://manabot/jobs` (while `doppler run -p manabot -c prd` holds `ETUDE_SERVER_URL`/`ETUDE_SERVER_KEY`).

## 2026-12-12 experiment-review (pass 2)
- Audit passed: plain opening, one lead figure, claims match the R2-audited tables (loopflow/prd), cost stated once, revisit triggers present. `report()` wires tier/verdict/tags/revisit/lead/body; ledger row 162 has 7 columns, verdict `rejected`; `etude check` passes.
- No person present to record a decision in their own words. Assumption: the best-guess "rejected — keep standing defaults" stands, with no default changes to promote; final call rests with review of PR #1062. No digest roll-up: this is a standalone screen.
