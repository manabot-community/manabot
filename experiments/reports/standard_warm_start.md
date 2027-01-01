# Does Limited pretraining transfer to Standard?

The frozen Limited champion already beat `native-v4` on **73.4% of training-field games, 66.5% with unseen archetypes and 65.2% on late-event lists**. It played all 51 admitted cluster representatives without Standard training. The next question is whether starting from those weights improves learning over a cold start. The six full training runs have yet to start.

**Keep the frozen parent as the primary opponent.** Against the heuristic, the parent won 80.5% with training-field aggro but only 54.3% with midrange and combo. Track gains on synergy decks and late control alongside the aggregate. The 64-action policy clipped four combat choices in 768 games. [The safety check](#where-the-64-action-limit-binds) explains the trade-off.

## Zero-shot results against native-v4

| Parent pilots | Wins / games | Win rate | 95% interval |
| --- | ---: | ---: | ---: |
| Training field | 188 / 256 | 73.4% | 69.1–77.7% |
| Unseen archetypes | 113 / 170 | 66.5% | 59.6–73.3% |
| Late-event lists | 167 / 256 | 65.2% | 58.6–71.5% |

Etude replayed and verified all 768 games across 192 closed-list deals. Each deal crossed both decks and both starting seats. The unseen panel includes 21 deals between unseen decks and 43 against training decks. Across all four legs the parent won 169/256. The parent piloted a training deck in 86 of those games, winning 56. The unseen row excludes those games.

Intervals resample 64 deals within each panel, keeping the legs together and dividing total wins by eligible games in each draw (10,000 draws, NumPy seed 0, percentile bounds). They describe deal variation for one frozen checkpoint. Opponents and deck mix change across panels, so the differences cannot measure a training effect.

| Deck group | Training field | Unseen | Late |
| --- | ---: | ---: | ---: |
| Aggro | 132/164 (80.5%) | 57/96 (59.4%) | 110/148 (74.3%) |
| Midrange and combo | 25/46 (54.3%) | 39/48 (81.2%) | 25/48 (52.1%) |
| Control | 31/46 (67.4%) | 17/26 (65.4%) | 32/60 (53.3%) |

Each unseen group has just one archetype. Orzhov Amalia accounts for the strong unseen combo result. Late control combines 21/48 with 4/5C Control and 11/12 with Dimir Control. These small samples identify matchups to inspect after training.

### Wins by archetype

Each cell counts games the parent played with that archetype. A dash means the panel had no such games.

| Archetype | Training field | Unseen | Late |
| --- | ---: | ---: | ---: |
| 4/5C Control | 7/12 (58.3%) | — | 21/48 (43.8%) |
| Azorius Momo | 9/12 (75.0%) | — | 10/12 (83.3%) |
| Bant Airbending | — | — | 8/12 (66.7%) |
| Boros Aggro | 19/22 (86.4%) | — | — |
| Boros Momo | 10/12 (83.3%) | — | — |
| Boros Pixie | 9/12 (75.0%) | — | — |
| Boros Tokens | — | — | 6/12 (50.0%) |
| Dimir Aggro | — | 57/96 (59.4%) | — |
| Dimir Control | 24/34 (70.6%) | — | 11/12 (91.7%) |
| Grixis Aggro | 7/12 (58.3%) | — | — |
| Gruul Aggro | — | — | 4/12 (33.3%) |
| Izzet Mission | 1/10 (10.0%) | — | — |
| Izzet Prowess | 10/12 (83.3%) | — | 7/10 (70.0%) |
| Izzet Spellementals | 7/12 (58.3%) | — | 4/12 (33.3%) |
| Jund Sacrifice | 17/24 (70.8%) | — | 13/24 (54.2%) |
| Mono Green Aggro | — | — | 27/34 (79.4%) |
| Mono Green Landfall | 20/24 (83.3%) | — | — |
| Orzhov Amalia | — | 39/48 (81.2%) | — |
| Red Deck Wins | — | — | 28/36 (77.8%) |
| Selesnya Aggro | 38/46 (82.6%) | — | 10/12 (83.3%) |
| Selesnya Landfall | 10/12 (83.3%) | — | — |
| UR Aggro | — | — | 18/20 (90.0%) |
| UW Control | — | 17/26 (65.4%) | — |

## How to read the training comparison

Can a Limited policy beat a model trained from scratch on Standard after the same number of learner decisions? I expect the warm start to help most on familiar combat decisions and the 20% Limited mix to preserve more Limited strength at a cost on Standard. The warm runs retain the parent's lower policy damping, so the comparison measures the whole transfer recipe. The six training runs have a combined cap of $15.00. Local evaluation costs $0 in rentals.

Start with the three in-meta head-to-head curves at the largest multiple of 50 updates saved by all six runs. Each pair plays the same 64 deals within each seed. Each update covers 16,384 learner decisions. Compare the two seeds separately before interpreting averages. Repeat those comparisons at the four-hour endpoints to see how placement and game length affect the result. A pair that finishes on the common update counts toward both readings once. A run that exhausts its budget early cannot stand in for a full endpoint.

Both warm arms import only the u2500 EMA of the nine-set Limited champion. All arms start with empty AdamW moments, 0.01 decoupled weight decay and a fresh 25-update linear ramp to 0.0001. The rate stays there. The parent used plain Adam, so all three arms depart from its recipe. AdamW can shrink Limited-only word rows even when Standard games never touch them. This can affect measured forgetting.

Warm arms hold tau at **0.00726433** (rounded). The parent's saved `_training/config.json` and final `attempts/2478.json` specify a 4,000-update iteration schedule with 10,000 reference steps. At commit `ab5398067400`, the first and last iterations span 3,999 intervals. The next step after u2500 therefore uses `0.1 / (1 + 2500 / 3999 × 9999)^0.3`. The cold control starts at 0.1 with a power of 0.3.

Held-out TLA, FDN and DFT pools test retention with another 64 deals per set. DFT has 100 playable held-out pools. After 50 disjoint pairings, 28 pools return with different opponents.

## Which decks count

The engine admits **87 of 88** MTGTop8 entries, covering **174 of 176** event-weight points (98.9%). Checking sideboards as well gives the same result. Boros Dwarves (event 93995, list 913720, weight 2) fails both checks because `Kili the Resourceful` is unknown. Games use maindecks only.

| Panel | Lists | Clusters | Event weight | Closest training list |
| --- | ---: | ---: | ---: | ---: |
| Training field | 45 | 22 | 113 | — |
| Unseen archetypes | 14 | 7 | 28 | 36 swaps |
| Late events | 28 | 22 | 33 | 5 swaps |

A cluster connects maindecks within four card swaps, including chains of close finishes. The lowest admitted deck ID represents the cluster in evaluation. Training draws from all 45 lists in proportion to event weight, so the baseline describes a more evenly sampled field than training. The two seats draw independently and can mirror each other. The mixed arm spends 5% of games each on FDN, TLA, FIN and VOW, keeping both seats in the same format and set.

## Where the 64-action limit binds

**Keep the parent’s 64-action space and log clipping.** Changing the limit prevents direct checkpoint admission. The strict self-play audit alone missed an important case. In 32 deals swapped across seats, the frozen parent completed 64 games on 52 lists across all 23 archetypes. All 21,799 decisions fit, with a peak of 62 in Dimir Control against Grixis Aggro. Strict 512-action replay agreed on every count and winner. No runtime token or `NameScope` error occurred.

The larger baseline exposed **4 overflows in 72,984 parent decisions (0.0055%)**, in four different games. All four were combat damage assignments. Replaying each saved position with a strict limit of 64 raised a capacity error. A strict limit of 512 exposed the full choice.

- Mossborn Hydra had 65 allocations three times. Keeping the first 64 dropped the option to put all 64 damage on one blocker.
- Icetill Explorer had 97 allocations against Gene Pollinator. The prefix retained assignments of 2–65 damage to the blocker and omitted 66–98. The parent assigned 12 to the blocker and 86 to the defending player.

The parent won all four games under `first-legal`. Removing all four affected **deals** gives 181/248 (73.0%) in the training field, 111/168 (66.1%) unseen and 163/252 (64.7%) late. That sensitivity check cannot tell us which moves a wider policy would make. Check the recorded cutoff counts again after training, especially if large trample attacks become more common.

The audit deliberately oversampled five control and synergy decks. The baseline column includes every parent decision, including training decks in mixed deals. It uses the acting deck, with native heuristic actions handled inside the engine. Each overflow column gives the exact count over the adjacent decision total.

| Archetype | Weight | Audit decisions | Audit peak | Audit over 64 | Baseline decisions | Baseline over 64 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 4/5C Control | 11 | 2,544 | 29 | 0 (0%) | 9,586 | 0 (0%) |
| Azorius Momo | 12 | 175 | 11 | 0 (0%) | 2,436 | 0 (0%) |
| Bant Airbending | 2 | 181 | 61 | 0 (0%) | 877 | 0 (0%) |
| Boros Aggro | 6 | 212 | 14 | 0 (0%) | 2,462 | 0 (0%) |
| Boros Momo | 4 | 303 | 12 | 0 (0%) | 1,129 | 0 (0%) |
| Boros Pixie | 4 | 303 | 12 | 0 (0%) | 1,085 | 0 (0%) |
| Boros Tokens | 1 | 190 | 12 | 0 (0%) | 751 | 0 (0%) |
| Dimir Aggro | 9 | 200 | 11 | 0 (0%) | 9,652 | 0 (0%) |
| Dimir Control | 23 | 4,863 | 62 | 0 (0%) | 6,615 | 0 (0%) |
| Grixis Aggro | 2 | 351 | 62 | 0 (0%) | 1,698 | 0 (0%) |
| Gruul Aggro | 1 | 264 | 7 | 0 (0%) | 844 | 0 (0%) |
| Izzet Mission | 6 | 312 | 9 | 0 (0%) | 1,951 | 0 (0%) |
| Izzet Prowess | 5 | 182 | 9 | 0 (0%) | 1,918 | 0 (0%) |
| Izzet Spellementals | 3 | 154 | 8 | 0 (0%) | 3,067 | 0 (0%) |
| Jund Sacrifice | 13 | 2,341 | 51 | 0 (0%) | 5,235 | 0 (0%) |
| Mono Green Aggro | 7 | 170 | 19 | 0 (0%) | 2,667 | 1 (0.037%) |
| Mono Green Landfall | 4 | 453 | 61 | 0 (0%) | 2,766 | 2 (0.072%) |
| Orzhov Amalia | 10 | 4,169 | 23 | 0 (0%) | 5,828 | 0 (0%) |
| Red Deck Wins | 4 | 94 | 13 | 0 (0%) | 1,904 | 0 (0%) |
| Selesnya Aggro | 29 | 97 | 16 | 0 (0%) | 3,914 | 0 (0%) |
| Selesnya Landfall | 6 | 139 | 12 | 0 (0%) | 1,470 | 1 (0.068%) |
| UR Aggro | 3 | 140 | 7 | 0 (0%) | 1,363 | 0 (0%) |
| UW Control | 9 | 3,962 | 61 | 0 (0%) | 3,766 | 0 (0%) |

## Launch decision

**Hold launch.** On 2026-12-31 Etude rejected all three paired `rp-l40s-p2` quotes (`warm-standard-pure`, `warm-standard-mix`, `cold-standard`) at $1.09 per machine-hour. No GPU was rented.

The rejection returned the hourly rate only. Etude's scheduler prices **5.25 hours** for a new rental, combining the five-hour job timeout with the template's 900-second startup reserve. With two equal seeds, that implies **$2.86125 per run**, above the $2.50 cap. The earlier $2.4525 estimate assumed 4.5 hours. Keep the four-hour active target and $15.00 total cap. At this timeout a fresh paired rental fits at $0.95 per machine-hour or less.

Use the [local evaluation instructions](../README.md#standard-constructed-warm-start-experiment) for scoring. For training, quote each arm separately so Etude only considers its two seeds. An unfiltered launch can also queue paid evaluation. The L40S fits both seeds, a 4090 fits one run and a PRO 6000 fits four. Repeat the quotes with the corresponding template if placement changes. Only after approval and a fitting quote for all six runs, remove `--quote` to submit.

```sh
for arm in warm-standard-pure warm-standard-mix cold-standard; do
    doppler run -p manabot -c prd -- uv run --no-sync etude launch \
        experiments/standard_warm_start.py --revision "$(git rev-parse HEAD)" \
        --rent rp-l40s-p2 --job "$arm" --quote
done
```

## Reproduction notes

The comparison was specified in `52a657ce26`. The frozen checkpoint is `big_scene_9set_jace_r2/jace-geometric-fast@40902/out/policies/00002500-ema.safetensors` (SHA-256 `d108602d94f5f6b9b2a5a1763571e0a9b9e3a51d80c555762d178e8cdcfda9ca`). The engine card digest starts with `ede25189fd78` and the Standard corpus digest with `6ab4464e6450`.

On 2026-12-31, CPU smoke training saved one update per arm without loading parent weights. Etude reopened the three checkpoints, completed all three smoke matches with zero failures in 25.6 seconds and rendered the report in 0.3 seconds. A separate test loaded the actual parent into the policy and EMA and checked the empty AdamW state. The M4 Max MLX bfloat16 audit took 52.0 seconds for play and replay, with 1.14 GiB peak process RSS.

The single-worker MLX bfloat16 baseline took 140.1 seconds including startup. Etude recorded `standard-train-1dc8410d7b47`, `standard-held_out_archetype-e728f487b0a8` and `standard-held_out_late-a378e49fffba`. Each stored tournament contributed 64 completed matches with four valid legs. We joined the parent’s `plays` rows (seat 0) to deliveries by run and match and verified scores, seats and cutoff counts against all 768 game records.

The pre-launch replay used a fresh local track and the revised scoring sources (`3dd03e3e2d07`, previously `8afdf21dd058`). It took 152.1 seconds with one MLX worker and 1.27 GiB peak process RSS. All three tournament IDs, 768 winners and four clipped choices matched the published baseline. Seven games followed different action sequences despite matching policy seeds through the first difference. Five changed length, giving **72,980** parent decisions on replay. The traces omit action probabilities, so the cause is unresolved. The tables above use the original **72,984** decisions in `baseline.json`.

Fetch `admission.json` (all lists), `audit.json` (self-play) and `baseline.json` (one row per parent game with replay digest and clipped choices) together.

```sh
doppler run -p manabot -c prd -- uv run --no-sync python -m manabot.data fetch \
    experiments/data/standard_warm_start
```
