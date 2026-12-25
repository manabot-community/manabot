> **Status: Agent-written draft (not human-edited).**
> Saved here as source material for Jack Heart's human-written milestone post.
>
> **Fact-check / refresh notes before human rewrite:**
> - **Standing recipe moved past `tla-v3` (`w384l8`, v11):** Manabot is now on `tla-v4` Scene (`W384L12_P6` / `W256L12_P6`, packed rotary Transformer over card ability programs), with `RTX PRO 6000 Blackwell (G4)` and `L40S` replacing Colab L4 as defaults (`manabot/RESEARCH.md`).
> - **Set count & multi-set curriculum:** Live runs now cover 9 sets (`big_scene_9set_jace`, `big_scene_9set_jace_r2`) rather than only 4 sets (TLA/FDN/FRA/VOW).
> - **Credit assignment & ExIt updates:** `credit_assignment_forks` (Dec 12) tested nine Scene credit-assignment forks and kept standing defaults; `small_exit_v2` and `post_plateau_exit` (Dec 12–14) tested hybrid Scene ExIt and distillation anchors.
> - **Lab URLs:** Section III links below have been updated to point at the new public research-area pages (`lab.manabot.gg/inquiries/<slug>`).

# Let’s Study Magic: The Gathering Agents Together

*A researcher’s map of Manabot: what is working in our Rust rules engine and self-play pipeline today, which methods we adopted from the literature, and the open frontiers where you can make an impact quickly.*

*Agent-written draft for Jack Heart · December 2026*

On Sequoia Capital’s Training Data podcast, recorded live at the No Limit poker bot finals, Alfred Lin asked OpenAI’s Noam Brown — co-creator of Libratus, Pluribus, and CICERO — whether any unsolved game remained that he wanted to see AI tackle. Brown didn’t hesitate:

> “No, I don’t think there’s any. I think if a team were to spend even a few months, or even one person, actually, if one person were to spend a few months focused on making an AI to play a particular game, I think you could get the AI to play that game at a superhuman level. I struggle to think of any.”

He is probably right that mastering almost any game no longer waits on a brand-new theoretical paradigm. Yet nobody has built a superhuman AI for Magic: The Gathering — at least not for the game humans actually sit down and play. Over the last two years I have been building Manabot: a deterministic Rust rules engine (`managym`), a local browser table for playing and stepping through replays (Academy), and a self-play RL, belief, and search stack (`manabot`).

This post is meant to let an experienced RL or game-AI researcher ramp up in ten minutes: where the pipeline actually works today, what we adopted from papers like Ataraxos and Magnetic Mirror Descent, where our search and belief stacks still fall short, and the specific open problems where a sharper method can beat our standing baseline.

## I. Why Magic — and why now

Most game benchmarks isolate one axis of difficulty: Go isolates perfect-information spatial planning; Poker isolates hidden-information equilibrium over a fixed 52-card deck; Diplomacy isolates natural-language negotiation. Magic is unusual because it is a deterministic, replay-verifiable lab for executable rules, recurring distribution shift, hidden-state inference, and coupled multi-stage decisions — all in one game.

Every card is a small formal program that can rewrite the environment’s rules (replacement effects, triggers, layer interactions, alternate costs). Every few months a new set drops hundreds of unseen programs into the pool. In Limited Magic, eight players draft from hidden boosters, build 40-card decks, and play matches against opponents whose hands and decklists are hidden — where two untapped Islands alter the meaning of every attack.

Historically, the bottleneck was simply the simulator. Tabletop clients like Forge and XMage cover huge card pools in Java, but aren’t headless, cloneable, zero-copy simulators fast enough for millions of RL rollouts; custom research sims stripped away most of the rules and cards. Coding agents collapsed that wall. `managym` now covers 1,569 deck-eligible cards across real Limited sets — Avatar: The Last Airbender (TLA), Foundations (FDN), Reality Fracture (FRA), and Innistrad: Crimson Vow (VOW) — checked against a 278-example Comprehensive Rules ledger, fast enough to train self-play transformers for a few dollars on a single L4.

## II. What works today: the pipeline

The codebase splits strictly one way: `managym` has zero dependency on PyTorch, Gymnasium, or `manabot` (independent stacks like Ryan Saxe’s `jace` build directly on it), while `manabot` holds our reference policy/value architecture, damped self-play trainer, belief/search modules, and paired evaluation harness.

*Figure: End-to-end training & evaluation pipeline today* — `managym VectorEnv (256 streams) → v11 CSR slabs + catalog_tokens() → Card GRU + Live-token Attn + focus_film → Same-seat GAE (γ=1, λ_π=0.5, λ_v=0.8) → Top-25% filter (q=0.75) → Damped Policy + Dual KL + z-loss → 4-leg Paired Eval + BLAKE3`. Beside the loop (not yet closed back into self-play): `PossibleWorldSpace` + sequential `OpponentHandPredictor` and CPU magnetic-mirror / PUCT search.

1. **Engine & observation contract (`managym`).** The rules engine is a continuation-based Rust state machine (`Decision` + typed `ObjectId`s) that owns all state transitions, supports full-clone search branching (`PossibleWorldSpace`), and verifies every scored game with a BLAKE3 state digest. Trivial single-action choices are skipped universally (`skip_trivial=True`, folding indistinguishable offers so every surfaced decision has ≥ 2 distinct legal choices). `Observation::for_player` enforces viewer safety at the source (stripping hidden hands, library order, and closed opponent decklists), and `VectorEnv` releases the GIL to pack variable-sized boards directly into cache-aligned v11 CSR slabs.
2. **Policy & value architecture (`manabot`).** A key design choice is no hand-coded card features or opaque card-ID tables. Each card’s typed rules program (`catalog_tokens()`, emitted directly from its Rust `CardDefinition`) passes through a token embedding and GRU. Every object stream (numeric stats, card definitions, links, local facts, shared effects) is normalized to one scale (`stream_norm`) before mixing across valid objects via pre-norm packed live-token self-attention stabilized with parameter-free QK-RMSNorm (Dehghani et al., 2023). Variable-length legal offers share one action head conditioned on up to two focused post-attention object embeddings via FiLM (Perez et al., 2018): `focus_film` lets an offer like “attack with this 4/4” vs. “leave it back” scale multiplicatively by the creature’s representation (0.457× NLL vs. an additive head when paired with `stream_norm`). A masked-mean readout feeds a categorical win/draw/loss value head (`V = P(win) − P(loss)`). Portable `.safetensors` checkpoints run on both PyTorch and Apple Silicon MLX.
3. **Self-play RL objective (`DampedPolicyLearning`).** Training uses terminal win/loss/draw outcome only — zero reward shaping — across lockstep two-seat self-play streams (complete-games closure by default; exact-quota bootstrap available as a switch). Rather than inventing an RL rule from scratch, we adapted the regularized self-play recipe from Ataraxos (Nature, 2026) and tested its components one switch at a time:
   - **Ataraxos (2026)** — Clipped surrogate, dual reverse-KL damping (collection KL 0.1 + decaying magnet KL `τ_i = 0.05/i^0.3`), inclusive top-quartile filter (`q=0.75`, floor `0.01`), categorical WDL CE (`λ_v=0.8`), 1-epoch updates, power-law LR schedule, and 0.999 EMA weights. Changed: no learned setup, variable legal actions scored on focus objects, no ordered past moves by default yet.
   - **Magnetic Mirror Descent (Sokota et al., 2022)** — Reverse-KL pull toward a fixed magnet reference (uniform over MTG action types, then uniform within each type) and our local-update test-time search (Ataraxos S3.7 eq. 7–8).
   - **PPO & GAE (Schulman et al., 2017; 2015)** — Clipped ratio (`ε=0.2`) and undiscounted (`γ=1`, `λ_π=0.5`) same-seat transition-end GAE, without advantage normalization so the 0.01 filter floor stays in outcome units.
   - **PaLM z-loss & QK-RMSNorm (Chowdhery et al., 2022; Dehghani et al., 2023)** — Extensions beyond Ataraxos: `logit_z_loss = 1e-4` pins the shift-invariant legal-logit gauge, cutting w384l8 squared log-partition drift 38.3 → 5.8.
   - **Kickstarting (Schmitt et al., 2018)** — Opt-in decaying `KL(π_teacher ‖ π_student)` used for width scaling (`w160l8 → w384l8`) and multi-set trials (FDN+TLA).

   Standard systems hygiene handles the rest — 8-aligned bf16 attention heads, packed live-token attention, 256-row minibatches, fused Adam, Inductor `torch.compile`, and scoring every change at equal wall time on 4-leg crossed paired deals. On 7,859 TLA Premier Draft trophy decks, our standing anchor `tla-v1` (w160l8, 2,000 updates, ~514k games, 95.5M decisions, $7.76 on a 2-slot Colab L4) beats our fast (4.4 µs) Rust heuristic 65.6% of the time (89.0% vs. `native-v3`). Aligned bf16 (`tla-v2`) beat `tla-v1` 54.69% ± 3.23 at u400 in 1.38 fewer active hours, and `tla-v3` scales to w384l8 (~24.6M params, QK-RMSNorm, z-loss, 1 epoch).
4. **Where search, beliefs, and expert iteration actually stand.** Everything above is pure policy/value self-play. Beside the loop, we have working prototypes — and clear diagnostics on why none of them is closed back into training yet:
   - **Test-time search already works, at CPU latency.** Magnetic-mirror / local-update search over sampled worlds gains +12.5 (4 shuffles, 0.92 s/dec) to +17.4 (16 shuffles, 3.53 s/dec) win points over raw sampled policy — handily beating 1,024-sim determinized PUCT (+4.5 at 4.5 s/dec) — and climbs to +22.7 with oracle hands.
   - **Closed-decklist hand beliefs exist, but barely read opponent behavior yet.** `OpponentHandPredictor` (MTG-545) models `P(H | D, obs)` sequentially without replacement over feasible worlds in `PossibleWorldSpace`. On closed TLA games it beats physical deals by 0.2367 nats/card — mostly card-survivorship prior — while beating a shuffled same-turn observation control by only 0.0138 nats/card, with zero signal on turns 1–6.
   - **Expert iteration and R-NaD are not closed yet.** In July 2026 our first KataGo-style search-and-distill round (`exp-07`) lost 25.8%–74.2% to Round 0, and replacing rollouts with an early value head (`exp-10`, mid-game Spearman 0.12–0.32) beat greedy play (60.25%) yet lost 76.5% to faster Rust random playouts (0.21 ms vs. 34 ms policy playouts). DeepNash R-NaD is not implemented.

## III. Open research areas — where you can move the needle

Beating a 4-microsecond heuristic two-thirds of the time is proof of life, nowhere near a strong human drafter. Below are the six active fronts from our research roadmap. Notice how almost every one of them — patience, search, drafting, and generalization — hits the same underlying keystone: learning a calibrated, long-horizon value function `V(s)` under hidden information.

### 1. Credit assignment, patience, and calibrated V(s)
Research area: [lab.manabot.gg/inquiries/credit-assignment](https://lab.manabot.gg/inquiries/credit-assignment)

Standard per-decision GAE (`λ = 0.50`) decays a surprise across eight mechanical decisions in a single turn to 1/256. Under Ataraxos’s top-quartile advantage filter (and keeping 100% of rows lost 41.7% at equal time in `tla_learning_utilization`), the actor hoards 73.1% of already-decided terminal moves while suppressing Pass priority down to 16.8%. Meanwhile our standing policy still plays completely memoryless without whole-game history.

| Credit clock | Pass priority retained (higher = holds up play) | Terminal moves hoarded (last move before end) |
| --- | ---: | ---: |
| Per-dec λ=0.50 | 16.8% | 73.1% |
| Per-dec λ=0.85 | 16.9% | 31.5% |
| Own-turn λ=0.50 | 27.5% | 12.9% |

*Source: `tla_turn_lambda.md`.*

### 2. Belief modeling & public history across open/closed decklists and formats
Research area: [lab.manabot.gg/inquiries/belief-modeling](https://lab.manabot.gg/inquiries/belief-modeling)

With `C(35, 7) ≈ 6.7M` possible hands per deck, independent per-card marginals lose explaining-away correlations (holding up `{1}{U}` on turn 3 raises both Counterspell and Bounce; casting Bounce on turn 4 explains away the turn-3 pause). Our diagnosis of MTG-545’s 0.014 nats/card behavioral gap identified three concrete culprits: additive-before-tanh context cancellation in `HandHead`, unweighted board-mean pooling that drowns out untapped lands, and zero between-decision public history. Even harder is extending beliefs across regimes: open decklists (Constructed tournaments), closed Limited (unknown 40-card builds from a known set pool), and closed Constructed metagames.

### 3. Closing search and expert iteration into self-play
Research area: [lab.manabot.gg/inquiries/search-and-exit](https://lab.manabot.gg/inquiries/search-and-exit)

Magnetic-mirror search already delivers +17.4 points over raw policy (+22.7 with oracle hands), proving massive headroom on tactical and imperfect-information lines — yet runs at 0.9–3.5 s/dec on CPU and never feeds back into the learner. Two high-leverage openings: (a) a matched-compute test plugging learned behavioral beliefs into mirror search to close the +17.4 → +22.7 oracle gap, and (b) batched GPU leaf evaluation + confidence-gated search fast enough to revisit KataGo-style expert iteration.

| Experiment | Result | Notes |
| --- | --- | --- |
| R1 vs R0 (ExIt, July 2026) | 25.8% win rate | Weak leaf V forced expensive full rollouts |
| V-search vs Random rollouts (July 2026) | 23.5% win rate | V-search beat V-greedy (60.25%), lost to 0.21 ms Rust rollouts |
| PUCT-1024 (Nov 2026) | +4.5 win pts | vs. raw sampled policy |
| Mirror-4 (Nov 2026) | +12.5 win pts | 4 shuffles, 0.92 s/dec |
| Mirror-16 (Nov 2026) | +17.4 win pts | 16 shuffles, 3.53 s/dec |
| Oracle-16 (Nov 2026) | +22.7 win pts | Ceiling with oracle opponent hands |

### 4. Drafting and 40-card deckbuilding RL
Research area: [lab.manabot.gg/inquiries/drafting-and-deckbuilding](https://lab.manabot.gg/inquiries/drafting-and-deckbuilding)

Playing 40-card decks is only one third of Limited Magic. `managym.format` already enforces Limited and Constructed legality and exposes batched NumPy action masks (`docs/deck-building.md`), yet no agent in the repository drafts an 8-seat pod or builds a 40-card deck from a 45-card pool. Evaluating candidate builds via brute rollouts explodes (~150 network forwards/game × 100 games ≈ 15,000 forwards per candidate); tractable deckbuilding and Pack 1 Pick 1 drafting require a calibrated single-call `V` over pools and synergies.

### 5. Cross-set generalization, continual retention, and league play
Research area: [lab.manabot.gg/inquiries/cross-set-generalization](https://lab.manabot.gg/inquiries/cross-set-generalization)

In a controlled probe, stripping opaque card IDs so the network read only `managym`’s typed rules-program tokens jumped held-out card accuracy from 0% to 91.7%. Yet in live RL, our TLA champion (65.6% on TLA) dropped to 45.5% zero-shot on Foundations, and FDN-only training hit 65.2% on FDN while catastrophically forgetting TLA (26.9% vs. heuristic; 17.7% vs. its own teacher). Joint FDN+TLA training kept both above 62%, but at unequal 65/35 exposure and 1.5× wall-clock cost.

| Training regime | Held-out Foundations (FDN) | Held-out Avatar (TLA) |
| --- | ---: | ---: |
| TLA teacher zero-shot | 45.5% | 65.6% |
| Joint FDN+TLA (u800) | 64.4% | 62.3% |
| FDN-only (u800) | 65.2% | 26.9% (forgotten) |

### 6. High-variance evaluation and human-pace benchmarking
Research area: [lab.manabot.gg/inquiries/evaluation-and-benchmarking](https://lab.manabot.gg/inquiries/evaluation-and-benchmarking)

Suppose you build an agent you believe is superhuman — how do you prove it? Magic combines the hardest measurement constraints of Chess and Poker at once. Chess Elo spans ~1,850 points (1000 → 2850), so a 400-point gap is obvious in ten games. MTGO Elo is compressed into a ~400-point band (1600 → 2000) where even all-time greats top out near 65–70% competitive match win rate; detecting a +5% edge (55% vs. 50%) at 95% confidence takes ~1,500 raw games. Libratus solved poker variance by playing 120,000 hands in 20 days (~1,500 hands/day per pro); a serious human Magic player hits cognitive fatigue after ~10–15 games a day.

| Metric | Value |
| --- | --- |
| Chess Elo spread | ~1,850 pts (1000–2850) |
| MTGO Elo spread | ~400 pts (1600–2000) |
| Poker human pace | ~1,500 hands / day |
| Magic human pace | ~10–15 games / day |

## IV. Ramp up & jump in

You don’t have to adopt our training stack to contribute. `managym` installs cleanly without PyTorch, Rust, or `manabot` and ships with Academy for local play and replay inspection:

```sh
uv venv --python 3.13
uv pip install --python .venv/bin/python --only-binary :all: 'managym[academy]'
uv run --no-project managym academy
```

Any Python callable `(obs) -> int | probs` or `managym.policy.Policy` plugs straight into the engine and Academy:

```sh
uv run --no-project managym watch --bot1 ./my_bot.py:choose --bot2 heuristic
```

If you want to build directly on the reference RL stack, `manabot` exposes a documented 15-module library API, every promoted win and rejected idea lives in `experiments/ledger.tsv` and [lab.manabot.gg/inquiries](https://lab.manabot.gg/inquiries), and Etude handles reproducible GPU launches and source fingerprinting.

*Manabot is licensed under the MIT licence. Manabot is an independent research project and unofficial Fan Content permitted under the Wizards of the Coast Fan Content Policy. Not approved or endorsed by Wizards. Portions of the materials used are property of Wizards of the Coast. ©Wizards of the Coast LLC.*
