# Open Choices & Assumptions (Reversible)

1. **Dropped 1-seat PFSP / opponent snapshot pool in favor of homogeneous 2-seat self-play:**
   - The brief proposed an opponent snapshot pool / PFSP alongside cross-archetype matchup sampling.
   - Passed over because (a) `SelfPlay` on `origin/main` has no opponent-policy PFSP loop (`SnapshotConfig` is board-state replay), and (b) `archetype_league` (`732aa6`, `experiments/reports/archetype_league.md`) demonstrated on the exact same `GEO_FAST_U2500` (`W384L12_P6`) checkpoint that 1-seat PFSP/lagged-opponent training costs `2.3×` more per learner transition, triggers multi-model CUDA VRAM OOMs on 22–48 GiB GPUs, elevates chump-blocking, and trailed homogeneous 2-seat self-play (`-2.15 pp` at `u300`).
   - Reversible: homogeneous 2-seat self-play over the full tier-weighted cross-archetype Standard roster exposes every archetype to the entire field at full 2-seat efficiency; a co-evolution/league follow-up can fork from these endpoints if cyclic metagame drift actually appears.

2. **Kept `max_actions=64, action_overflow="first-legal"` (not raised to 128):**
   - Verified via live probe that (a) `runtime.create_policy` rejects `pretrained` when `PolicySpace` differs (`max_actions=128` fails admission against `GEO_FAST_U2500`), and (b) 64 games across all 24 admitted archetype labels (11,241 decisions) peaked at 61 legal actions with 0 decisions > 64 and 0 runtime token errors.
   - Reversible: Pass 3 runs a `>= 64`-game neural `geo-fast-u2500` audit under `action_overflow="error"` vs `max_actions=512`; if neural play surfaces non-trivial `>64` overflows on any combo/control shell, we can either log & accept (if rare) or relax `create_policy`'s `max_actions` check in a tiny follow-up.

3. **Fresh WSD schedule uses indefinite plateau (`peak_lr=1e-4, final_lr=1e-5`, `25u` warmup, no early decay):**
   - Matches the brief ("fresh WSD warmup/plateau LR schedule") and keeps matched-compute 4.0h runs comparable across GPUs with different update speeds (`rp-l40s-p2`, `vast-4090-s2`, `rp-pro6000-s8`) while remaining cleanly continuable (`etude continue`) into a decay tail.
   - Trade-off noted: `archetype_league` Stage 1R saw fresh `peak_lr=1e-4, tau_scale=0.1` hurt *in-distribution* Limited continuation (`-5.25 pp`). Here the target is out-of-distribution 60-card Constructed with a matched `cold-standard` control that needs standard early-training scales; `warm-standard-mix` (20% Limited anchor replay) directly tests whether replay mitigates any warm-weight drift, and a conservative-LR follow-up (`5e-5`) can be added if warm arms show early regression on Limited retention.

4. **Held-out unseen Standard archetypes (`Dimir Aggro`, `Orzhov Amalia`, `UW Control`):**
   - Selected one Aggro, one Midrange/Combo, and one Control shell that are each `>= 36` card swaps away from every other deck in the 87-deck corpus (`Dimir Aggro`: 36 swaps, `Orzhov Amalia`: 50 swaps, `UW Control`: 38 swaps), while leaving strong Aggro (`Selesnya`, `Boros`, `Mono Green`, `Azorius Momo`, `Izzet Prowess`), Combo/Midrange (`Jund Sacrifice`, `Izzet Mission/Spellementals`), and Control (`Dimir Control`, `4/5C Control`) shells in `train`.
   - Reversible: split membership is purely configuration in `manabot/recipes/standard_corpus.py` / `scripts/standard_corpus.py` before corpus publication.

5. **GPU packing `Resources(vram_gb=20, ram_gb=16, vcpus=4)` vs brief's `Resources(vram_gb=20, ram_gb=20, vcpus=5)`:**
   - Both pack identically on `rp-l40s-p2` (2/2 slots, VRAM-bound at 40/44 GiB) and `vast-4090-s2` (1/1 slot, VRAM-bound at 20/22 GiB), while `ram_gb=16, vcpus=4` additionally packs 4/4 slots on `rp-pro6000-s8` (80/80 VRAM, 64/64 RAM, 16/16 vCPUs) with `2.4×` headroom over the observed 6.72 GiB RSS of `W384L12_P6`.

6. **Training roster repeats all 45 `train` lists by their event weight (`113` entries across 22 clusters) rather than only 22 single representatives:**
   - Preserves exact cluster tier-weights (`sum = 113`) while giving RL flex-slot diversity within each training archetype and maintaining zero leakage (`min_dist >= 5` to `held_out_late`, `>= 36` to `held_out_archetype`). Evaluation still scores strictly on the deduplicated canonical representative per cluster so near-duplicates never inflate eval metrics.

7. **Warm arms hold the parent's `tau` (`tau_scale=0.0067, tau_power=0`) instead of restarting at `tau_scale=0.1` (plan review, 2026-12-31; supersedes the `tau` half of #3; wants approval before launch):**
   - A pretrained start zeroes `learner_transitions`, and `DampedPolicyLearning.rates` reads `tau` from that same clock, so "fresh LR schedule" as first planned also put warm weights back at `tau = 0.1`, about 15x the parent's endpoint. The brief asks for a fresh optimizer and a fresh LR schedule, and says nothing about `tau`.
   - Best guess: keep the mature `tau` on warm arms. `archetype_league` Stage 1R reset both on this checkpoint and lost `-5.25 ± 3.87 pp` with more chump-blocking; the parent was still improving at the mature value; and the first hundred updates are a large share of a 4.0h run.
   - The case for fresh `tau`: 4,105 new words start at zero and more entropy may help the policy try unseen cards. The Stage 1R evidence is one seed, in-distribution, and confounded with LR.
   - Cost to flip: one line in `build_settings` before launch. After launch it is a rerun of the four warm runs (~$10).

8. **Arms are compared at the largest common u50 update, with the 4.0h endpoint secondary (plan review, 2026-12-31):**
   - Six 20 GiB jobs cannot share one host, so equal seconds do not mean equal compute across differently packed machines. Exact quota makes each update exactly 16,384 learner decisions, which is comparable anywhere. The 4.0h stop from the brief is unchanged.

9. **Frozen census interpretation (Pass 1).** The six raw arrow labels resolve by list contents and nearest named shells to Selesnya Aggro (912137), Dimir Aggro (915390), UW Control (913714), Dimir Control (922673), 4/5C Control (924384), Red Deck Wins (922645). 924384 and 922645 are the least certain, 20 and 17 swaps from their nearest named lists. Keep raw labels and event weights, use the smallest deck ID as the cluster ID, and hold out late components only when *every* entry is late. Independent Standard draws allow mirrors. The source and schedule return together so a mixed roster cannot silently lose its intended weights in the example.

10. Pass 2 found that self-play uses torch.optim.Adam. Use AdamW with PyTorch's default 0.01 decoupled weight decay for all three arms, retaining learner eps=1e-5 and fused execution. Leave existing recipes and serialized settings unchanged. The warm vs cold contrast still varies tau, so it measures the transfer recipe as a whole.
11. Etude smoke stages even unused inputs before calling train. Use the pinned run-relative key for hosted delivery and the verified Manabot cache file URI locally. One indexed match plays all four crossed legs. Tags describe both decks in a deal. Use leg-level scores to attribute play to the actual archetype.

12. DFT has only 100 playable held-out pools. Use the same circle tournament as Standard on up to 128 pools per set. DFT rotates opponents after 50 disjoint pairs for 64 distinct pairs, so 28 of the 100 pools appear twice.

13. Pass 3 uses training-only Etude quotes by job. Unfiltered launch includes the three local baseline tournaments in the rental request. The pair of seeds in each job fits on one L40S and avoids leaving a third seed-filtered run alone. Omit explicit --source on launch to use the template's scoped r2://manabot/jobs delivery listing. Keep the original $2.45 per run and four active hours even if capacity is unavailable.
14. Baseline scores use all valid four-leg deals, filtered to the actual parent pilot's split. Report 95% percentile intervals resampling the 64 deals with replacement 10,000 times (NumPy default_rng(0), ratio of totals) and publish one parent row per game with the audit. These describe deal variation only.

15. The full baseline disproved the assumption that 64 always covers Standard. Keep first-legal for compatibility with the parent. Strict 64/512 replays confirmed all four clips came from damage distribution, including a 97-choice Icetill Explorer attack. Excluding all affected deals moved every panel by <0.6 pp. Recheck counts at trained endpoints. A wider policy would require a separate checkpoint admission decision.

16. **AdamW with 0.01 decay on all arms wants approval with #7 before launch (built review, 2026-12-31).** The brief says "fresh AdamW optimizer state"; the standing learner is Adam, and the parent trained with it. Pass 2 added an opt-in `adamw_weight_decay`. Best guess: the ask was a fresh optimizer, and plain Adam with empty state is the cleaner control, because decay shrinks untouched Limited word rows 2-4% over the run and that lands in the retention number. Kept as built because the brief names AdamW and the effect is small. Flip is one line before launch, a ~$15 rerun after.

17. **Per-run cap raised from the plan's $2.45 to $2.50 (built review).** The brief's cap is $15 total; `6 x 2.50 = 15.00`. The only quote seen was $2.4525 per run on `rp-l40s-p2`. If Etude prices the 5.0 h timeout instead of 4.5 h, nothing fits and the launch approval must pick shorter runs or a higher cap (repo ceiling is $25).

18. **`PARENT_TAU` corrected from 0.0067 to the parent's schedule value (built review).** Expected `0.00726` (iteration 2,500 of 4,000). The hold-vs-fresh question in #7 is unchanged.

19. Pass 3 review confirmed the parent schedule from config.json and attempts/2478.json at ab5398067400. Use the continuation value at iteration 2501, as in credit_assignment_forks, so progress is 2500/3999. This supersedes #7's number and #18's approximate denominator. Retain the requested AdamW choice pending pre-launch review.
20. All three $2.50 quotes were refused at $1.09/hour. The scheduler uses 5h + 900s startup = 5.25h, implying $2.86125 each when paired. #17 supersedes #13's cap. Do not shorten the run or change the cap to force a quote.
21. Keep published baseline.json intact as the original receipt. Verify the new scoring environment against it in a separate local track and record both sets of tournament IDs in the report if they differ.

22. Compress treats the three declared arms and the documented four-set mix as the supported roster choices. Keep the frozen census, event capture CLI, receipts, job configs and scoring labels. Use a single admission result for split selection and roster construction. Compare serialized offline seatings before and after, without replaying the historical MLX evidence under a new scoring digest.
