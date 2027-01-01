# Does Limited pretraining transfer to Standard?

Can a Limited policy beat a model trained from scratch on Standard after the same number of learner decisions? I expect the warm start to help most on familiar combat decisions and the 20% Limited mix to preserve more Limited strength at a cost on Standard. The warm runs retain the parent's lower policy damping, so the comparison measures the whole transfer recipe. The six training runs have a combined cap of $14.70. Local evaluation costs $0 in rentals.

## How to read the comparison

Start with the largest multiple of 50 updates saved by all six runs. Each update covers 16,384 learner decisions. Compare the two seeds separately before interpreting averages. The four-hour endpoints show how hardware placement and game length affect the result. A run that exhausts its budget early cannot stand in for a full endpoint.

Both warm arms import only the u2500 EMA of the nine-set Limited champion. All arms start with empty AdamW moments, 0.01 decoupled weight decay and a fresh 25-update linear ramp to 0.0001. The rate stays there. Warm arms hold tau at 0.0067. The cold control starts at 0.1 with a power of 0.3.

Each Standard panel uses 64 deals with closed lists. Four games per deal give each policy both decks on the play and draw. A training component contributes one representative to evaluation, regardless of event weight.

The unseen panel includes all 21 pairings between unseen components and 43 against the training field. For transfer, count only the games in which the policy piloted the unseen deck. The deck column identifies that side. Read the three broad groups first and treat individual archetypes as descriptive.

Held-out TLA, FDN and DFT pools test retention with another 64 deals per set. DFT has 100 playable held-out pools. After 50 disjoint pairings, 28 pools return with different opponents.

## Which decks count

The engine admits **87 of 88** MTGTop8 entries, covering **174 of 176** event-weight points (98.9%). Checking sideboards as well gives the same result. Boros Dwarves (event 93995, list 913720, weight 2) fails both checks because `Kili the Resourceful` is unknown. Games use maindecks only.

| Panel | Lists | Clusters | Event weight | Closest training list |
| --- | ---: | ---: | ---: | ---: |
| Training field | 45 | 22 | 113 | — |
| Unseen archetypes | 14 | 7 | 28 | 36 swaps |
| Late events | 28 | 22 | 33 | 5 swaps |

A cluster connects maindecks within four card swaps, including chains of close finishes. The lowest admitted deck ID represents the cluster in evaluation. Training draws from all 45 lists in proportion to event weight, so the baseline describes a more evenly sampled field than training. The two seats draw independently and can mirror each other. The mixed arm spends 5% of games each on FDN, TLA, FIN and VOW, keeping both seats in the same format and set.

## Is the 64-action limit safe?

**Keep 64 for this comparison.** On 32 deals with decks swapped, the frozen parent completed 64 MLX self-play games without a runtime token or `NameScope` error. All 21,799 decisions fit. The peak of 62 appeared in Dimir Control against Grixis Aggro (seed 99004). That leaves only two spare actions. Recheck after changing the card pool or the policy, especially for long games and library searches.

The audit covered 52 lists across all 23 admitted archetypes, with extra games on five control and synergy decks. It used strict 64-action encoding, then replayed each decision with a strict 512-action limit. Counts and winners agreed. Training keeps the parent's `first-legal` overflow setting for checkpoint compatibility. No game in the audit needed it. The sample cannot rule out rarer overflows.

| Archetype | Event weight | Decisions | Peak actions | Over 64 |
| --- | ---: | ---: | ---: | ---: |
| 4/5C Control | 11 | 2,544 | 29 | 0% |
| Azorius Momo | 12 | 175 | 11 | 0% |
| Bant Airbending | 2 | 181 | 61 | 0% |
| Boros Aggro | 6 | 212 | 14 | 0% |
| Boros Momo | 4 | 303 | 12 | 0% |
| Boros Pixie | 4 | 303 | 12 | 0% |
| Boros Tokens | 1 | 190 | 12 | 0% |
| Dimir Aggro | 9 | 200 | 11 | 0% |
| Dimir Control | 23 | 4,863 | 62 | 0% |
| Grixis Aggro | 2 | 351 | 62 | 0% |
| Gruul Aggro | 1 | 264 | 7 | 0% |
| Izzet Mission | 6 | 312 | 9 | 0% |
| Izzet Prowess | 5 | 182 | 9 | 0% |
| Izzet Spellementals | 3 | 154 | 8 | 0% |
| Jund Sacrifice | 13 | 2,341 | 51 | 0% |
| Mono Green Aggro | 7 | 170 | 19 | 0% |
| Mono Green Landfall | 4 | 453 | 61 | 0% |
| Orzhov Amalia | 10 | 4,169 | 23 | 0% |
| Red Deck Wins | 4 | 94 | 13 | 0% |
| Selesnya Aggro | 29 | 97 | 16 | 0% |
| Selesnya Landfall | 6 | 139 | 12 | 0% |
| UR Aggro | 3 | 140 | 7 | 0% |
| UW Control | 9 | 3,962 | 61 | 0% |

## Launch decision

Keep the four-hour target and **$2.45 per run**. On 2026-12-31, Etude reported that `rp-l40s-p2` had reached its machine limit and `vast-4090-s2` had no available machines. It rejected the `rp-pro6000-s8` quote at $2.69 per machine-hour. No provider returned a qualifying quote. No GPU was rented. Recheck before launch and allow at least 4.5 funded hours per run including setup. The job timeout is five hours.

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

Fetch the per-list checks in `admission.json` and the game and decision counts in `audit.json` with the following command.

```sh
doppler run -p manabot -c prd -- uv run --no-sync python -m manabot.data fetch \
    experiments/data/standard_warm_start
```
