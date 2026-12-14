# v0.3.4

## managym

- Play every card in the post-rotation Standard set lists, including all 306 Star Trek cards ([#1049](https://github.com/manabot-community/manabot/pull/1049)). You can also open Star Trek Play Boosters ([#1073](https://github.com/manabot-community/manabot/pull/1073)) and build from complete Marvel Super Heroes and Spider-Man Limited pools ([#1064](https://github.com/manabot-community/manabot/pull/1064), [#1087](https://github.com/manabot-community/manabot/pull/1087)).
- Play 96 more Crucible cards ([#1095](https://github.com/manabot-community/manabot/pull/1095), [#1096](https://github.com/manabot-community/manabot/pull/1096)). Choose a companion before drawing your opening hand, reveal a Chancellor, cast either half of a split card, or use Plot, Prototype and Scavenge. Both players can still see which companion was declared after it moves to hand.
- Modal abilities on the same permanent now track their choices independently. Choosing a mode on one ability leaves the other ability’s modes available ([#1093](https://github.com/manabot-community/manabot/pull/1093)).
- New rules support includes suspend, harmonize, endure, mobilize, behold, renew, conspire, embalm, miracle reveals, dilemma choices, and chosen-source damage prevention.
- With Brad Boimler, Eager Ensign’s replacement effect active, assigning all three of Crashing Wave’s stun counters to one creature puts four counters on it. Splitting the assignment two and one puts three counters on the first creature and two on the second. Crashing Wave places the counters together after the last choice.
- If you tap two creatures to pay for Conspire and sacrifice the Raiding Schemes that granted it to pay for Archon’s Glory’s bargain cost, there is no copy trigger. Sacrificing a different enchantment leaves the paid grant in effect and triggers the copy. Once the trigger is on the stack, it stays there if Raiding Schemes leaves the battlefield.
- Casualty now supports more than eight grants. Casting prompts identify each grantor and warn when a payment would remove it. If you sacrifice Silverquill, the Disputant while casting, its Casualty ability won’t trigger even if another Silverquill remains.
- The built-in heuristic and Academy read legal decisions directly from a viewer-safe `DecisionView`. Frequently used engine structs are smaller, and the card catalog has its own allocator heap.
- Academy replays MTG Arena logs (`mtg_arena_log`) even when cards are missing from the engine catalog. The board and text observations show what granted a mana ability, which rules apply to each player and the choices made as permanents entered ([#1091](https://github.com/manabot-community/manabot/pull/1091)).
- Academy search accepts v11 `ObservationLayout` or Scene `DecisionFormat` with `DecisionRows`.

## manabot

- The hosted default on `policies.manabot.gg` is the 19.0M Scene policy `w256l12-p6.2026-12-10@u1500-ema` (75.31% ± 1.60% vs. `native-v4` on 160 held-out TLA deals). `managym play` loads it on MLX or Torch with `manabot>=0.3.3`.
- Scene search works on Torch and MLX in Academy Play, Watch, and Analysis, in `flat_mirror`, `mirror_tree`, and PUCT evaluation, in Forge search, and in pure and hybrid Expert Iteration. With `manabot>=0.3.4`, search the hosted policy with `managym play --opponent manabot --decklists open --search '{"rollouts":64,"depth":12}'`.
- `tla_trophy.settings` defaults to the Scene `W384L12_P6` (`tla-v4`) recipe with EMA export and memory-capped micro-batching.
- Scene self-play now handles linked exile and delegated library searches across nine sets. The curriculum report covers the first 1,000 updates ([#1042](https://github.com/manabot-community/manabot/pull/1042)).
- Run evaluation probes and Forge matches on all 14 registered 17Lands trophy sets. Narrow checkpoints can play with wider evaluation layouts ([#1092](https://github.com/manabot-community/manabot/pull/1092)). Curriculum training reports progress by cohort, adds an observe-only paired-deal probe, and supports warmup-stable-decay learning rates (`WsdSchedule`).

## Operational notes

- On `0.3.0`–`0.3.2`, the first default launch downloads the 73 MiB checkpoint and exits with a compatibility error. Subsequent launches with that cache play against Heuristic. On any `0.3.x` release, select the previous policy with `managym play --opponent tla-trophies-tau-x2-1000`.
- Published v11 flat observation and model APIs emit `DeprecationWarning` ahead of removal in `0.4.0`. Pass `scene=None` on `0.3.4` to keep running v11 recipes. Historical v11 checkpoints rebind renamed crew/saddle and web-slinging tokens.

`manabot==0.3.4` installs the matching `managym==0.3.4` engine.
