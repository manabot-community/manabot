from pathlib import Path
import json
doc=Path('experiments/reports/standard_warm_start.md')
s=doc.read_text()
title,body=s.split('\n\n',1)
lead="""The frozen Limited champion already beat `native-v4` on **73.4% of training-field games, 66.5% with unseen archetypes and 65.2% on late-event lists**. It played all 51 admitted cluster representatives without Standard training. The next question is whether starting from those weights improves learning over a cold start. The six full training runs have yet to start.

**Keep the frozen parent as the primary opponent.** Against the heuristic, the parent won 80.5% with training-field aggro but only 54.3% with midrange and combo. Track gains on synergy decks and late control alongside the aggregate. The 64-action policy clipped four combat choices in 768 games. [The safety check](#where-the-64-action-limit-binds) explains the trade-off.

## Zero-shot results against native-v4

| Parent pilots | Wins / games | Win rate | 95% interval |
| --- | ---: | ---: | ---: |
| Training field | 188 / 256 | 73.4% | 69.1–77.7% |
| Unseen archetypes | 113 / 170 | 66.5% | 59.6–73.3% |
| Late-event lists | 167 / 256 | 65.2% | 58.6–71.5% |

Etude replayed and verified all 768 games across 192 closed-list deals. Each deal crossed both decks and both starting seats. The unseen panel includes 21 deals between unseen decks and 43 against training decks. Across all four legs the parent won 169/256. Removing its 56/86 games won while piloting a training deck gives the unseen result above.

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
"""
for line in Path('.lf/scratch/scores.txt').read_text().splitlines():
 if line.startswith('|') and line.count('|')==9:
  vals=line.strip('|').split('|')
  lead+='|'+'|'.join([vals[0],*vals[-3:]])+'|\n'
assert 'Jund Sacrifice' in lead
body=body.replace('## How to read the comparison\n\n','').replace('Can a Limited policy','## How to read the training comparison\n\nCan a Limited policy')
body=body[:body.index('Each Standard panel uses')]+body[body.index('Held-out TLA'):]
s=title+'\n\n'+lead+'\n'+body
s=s[:s.index('## Is the 64-action')]+"""## Where the 64-action limit binds

**Keep the parent’s 64-action space and log clipping.** Changing the limit prevents direct checkpoint admission. The strict self-play audit alone missed an important case. In 32 deals swapped across seats, the frozen parent completed 64 games on 52 lists across all 23 archetypes. All 21,799 decisions fit, with a peak of 62 in Dimir Control against Grixis Aggro. Strict 512-action replay agreed on every count and winner. No runtime token or `NameScope` error occurred.

The larger baseline exposed **4 overflows in 72,984 parent decisions (0.0055%)**, in four different games. All four were combat damage assignments. Replaying each saved position with a strict limit of 64 raised a capacity error. A strict limit of 512 exposed the full choice.

- Mossborn Hydra had 65 allocations three times. Keeping the first 64 dropped the option to put all 64 damage on one blocker.
- Icetill Explorer had 97 allocations against Gene Pollinator. The prefix retained assignments of 2–65 damage to the blocker and omitted 66–98. The parent assigned 12 to the blocker and 86 to the defending player.

The parent won all four games under `first-legal`. Removing all four affected **deals** gives 181/248 (73.0%) in the training field, 111/168 (66.1%) unseen and 163/252 (64.7%) late. That sensitivity check cannot tell us which moves a wider policy would make. Check the recorded cutoff counts again after training, especially if large trample attacks become more common.

The audit deliberately oversampled five control and synergy decks. The baseline column includes every parent decision, including training decks in mixed deals. It uses the acting deck, with native heuristic actions handled inside the engine. Each overflow column gives the exact count over the adjacent decision total.

| Archetype | Weight | Audit decisions | Audit peak | Audit over 64 | Baseline decisions | Baseline over 64 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
"""+s[s.index('| 4/5C Control | 11 |'):]
base=json.loads(Path('experiments/data/standard_warm_start/baseline.json').read_text())
games=[g for p in base['panels'].values() for g in p['games']]
for line in s.splitlines():
 if not line.endswith('0% |') or line.count('|')!=6: continue
 name=line.split('|')[1].strip()
 rows=[g for g in games if g['archetype']==name]
 count=sum(r['decisions'] for r in rows)
 overflow=sum(r['overflows'] for r in rows)
 rate=f"{overflow} ({overflow/count:.3%})" if overflow else '0 (0%)'
 s=s.replace(line,line[:-4]+f'0 (0%) | {count:,} | {rate} |')
s=s.replace('Fetch the per-list checks in `admission.json` and the game and decision counts in `audit.json` with the following command.',"""The single-worker MLX bfloat16 baseline took 140.1 seconds including startup. Etude recorded `standard-train-1dc8410d7b47`, `standard-held_out_archetype-e728f487b0a8` and `standard-held_out_late-a378e49fffba`. Each stored tournament contributed 64 completed matches with four valid legs. We joined the parent’s `plays` rows (seat 0) to deliveries by run and match and verified scores, seats and cutoff counts against all 768 game records.

Fetch `admission.json` (all lists), `audit.json` (self-play) and `baseline.json` (one row per parent game with replay digest and clipped choices) together.""")
s=s.replace('Removing its 56/86 games won while piloting a training deck gives the unseen result above.', 'The parent piloted a training deck in 86 of those games, winning 56. The unseen row excludes those games.')
doc.write_text(s)
