# v0.4.2

Managym adds 2,265 card definitions (`5,120` → `7,385` across 207 sets),
closing *Wilds of Eldraine*, *The Lost Caverns of Ixalan*, *Murders at Karlov
Manor*, *Outlaws of Thunder Junction*, *The Big Score*, *Bloomburrow*,
*Duskmourn*, and the Cube staples cohorts, while starting *The Brothers' War*.
This patch also fixes unpreventable-damage counter replacements (CR 615.12),
graveyard/hand cast affordability when moving a spell shrinks available mana,
and infinite free-equip loops in the built-in heuristic.

## Fix rules, casting, and heuristic edge cases

- **Unpreventable damage still applies counter side effects (CR 615.12).**
  Anti-Venom, Horrifying Healer now puts `+1/+1` counters equal to the proposed
  damage even when damage can't be prevented, alongside Magma Pummeler and
  Polukranos, Unchained removing that many `+1/+1` counters. Stacked
  counter-removing preventions (such as Magma Pummeler with a shield counter)
  all commit instead of overwriting one another.
  [#1358](https://github.com/manabot-community/manabot/pull/1358)
- **Price and validate casts after the spell leaves its zone (CR 601.2a).**
  When a board static, mana ability cost, or cost modifier can observe a spell
  leaving the graveyard, hand, library, or exile (such as `Dragonfly Swarm` +
  `Raucous Audience` on `Fire Nation Attacks` flashback, or `Rubble Rouser`
  exiling `Tome Blast`), cast legality, pricing, and payment previews evaluate
  on an announced fork instead of crashing with an empty `PayOrNot` action
  space. Spells also no longer target themselves in the graveyard or exile.
  Fixes [#1348](https://github.com/manabot-community/manabot/issues/1348).
  [#1365](https://github.com/manabot-community/manabot/pull/1365)
- **Stop free no-op equip loops in the built-in heuristic.**
  Heuristic activation scoring now prices target-dependent cost discounts and
  skips targets blocked by protection, hexproof, or targeting restrictions,
  ranking the current Equipment holder last so discounted free equips
  (`Dwarven Mauler` + `Lavaspur Boots`) no longer loop. Each heuristic seat
  also caps non-pass priority plays at 64 per `(turn, step)` so native seats
  cannot hang inside `env.step(None)`.
  Fixes [#1344](https://github.com/manabot-community/manabot/issues/1344).
  [#1363](https://github.com/manabot-community/manabot/pull/1363)
- **Cap runaway token creation.** Token creation is capped at 250 per player
  so token doublers cannot exhaust host memory in self-play or evaluation.
  [#1267](https://github.com/manabot-community/manabot/pull/1267)

## Play 2,265 more cards across Standard, Limited, and Cube

- **Standard and Limited sets:** Completed *The Lost Caverns of Ixalan*
  (+261), *Duskmourn: House of Horrors* (+257), *Outlaws of Thunder Junction*
  (+245), *Murders at Karlov Manor* (+245), *Bloomburrow* (+233), *Wilds of
  Eldraine* (+225), and *The Big Score* (+22), and added the first 61 *The
  Brothers' War* cards.
  [#1303](https://github.com/manabot-community/manabot/pull/1303),
  [#1309](https://github.com/manabot-community/manabot/pull/1309),
  [#1315](https://github.com/manabot-community/manabot/pull/1315),
  [#1320](https://github.com/manabot-community/manabot/pull/1320),
  [#1328](https://github.com/manabot-community/manabot/pull/1328),
  [#1335](https://github.com/manabot-community/manabot/pull/1335),
  [#1347](https://github.com/manabot-community/manabot/pull/1347),
  [#1357](https://github.com/manabot-community/manabot/pull/1357),
  [#1362](https://github.com/manabot-community/manabot/pull/1362)
- **Cube staples and classic mechanics:** Added remaining Cube staple cohorts
  with full support for Rooms and door unlocks, Craft, Disguise and Collect
  Evidence, Cases, Plot and Saddle, Forage, Bargain and Gift, Discover,
  Monarch, shared Energy payments, Madness, Splice, Buyback, Miracle, Level
  Up, Fading, Monstrosity, Multikicker/Squad, and public permanent voting.
  [#1183](https://github.com/manabot-community/manabot/pull/1183),
  [#1195](https://github.com/manabot-community/manabot/pull/1195),
  [#1196](https://github.com/manabot-community/manabot/pull/1196),
  [#1199](https://github.com/manabot-community/manabot/pull/1199),
  [#1202](https://github.com/manabot-community/manabot/pull/1202),
  [#1203](https://github.com/manabot-community/manabot/pull/1203),
  [#1204](https://github.com/manabot-community/manabot/pull/1204),
  [#1205](https://github.com/manabot-community/manabot/pull/1205),
  [#1206](https://github.com/manabot-community/manabot/pull/1206),
  [#1214](https://github.com/manabot-community/manabot/pull/1214),
  [#1222](https://github.com/manabot-community/manabot/pull/1222),
  [#1233](https://github.com/manabot-community/manabot/pull/1233),
  [#1236](https://github.com/manabot-community/manabot/pull/1236),
  [#1237](https://github.com/manabot-community/manabot/pull/1237)
- **Rules engine precision:** Competing life-loss replacements can now be
  ordered by the affected player, face-down look permissions unify under one
  rule, `A Killer Among Us` keeps its chosen creature type secret until
  sacrificed, and `Forage` and `Collect Evidence` mana abilities pay inline
  during casting.
  [#1320](https://github.com/manabot-community/manabot/pull/1320),
  [#1340](https://github.com/manabot-community/manabot/pull/1340),
  [#1350](https://github.com/manabot-community/manabot/pull/1350),
  [#1353](https://github.com/manabot-community/manabot/pull/1353),
  [#1356](https://github.com/manabot-community/manabot/pull/1356)

## Operational notes

- Upgrade both paired packages together:
  ```bash
  uv pip install --upgrade managym==0.4.2 manabot==0.4.2
  ```
- This release stays patch-compatible with `0.4.0` and `0.4.1`: the published
  Python API is strictly additive, `MATCH_STATE_HASH_VERSION` stays `61`, and
  existing single-removal replays hash identically. Games that previously lost
  a second stacked counter removal or triggered the fixed heuristic equip loop
  will now produce the corrected game state.
  [#1358](https://github.com/manabot-community/manabot/pull/1358),
  [#1363](https://github.com/manabot-community/manabot/pull/1363)
- Download the updated Pitfight WASM archive and checksum from the GitHub
  release and verify `SHA256SUMS.txt` before installing:
  [WASM archive](https://github.com/manabot-community/manabot/releases/download/v0.4.2/managym-pitfight-wasm-0.4.2.tgz),
  [SHA-256 checksum](https://github.com/manabot-community/manabot/releases/download/v0.4.2/SHA256SUMS.txt),
  [Pitfight WASM quick start](https://github.com/manabot-community/manabot/blob/v0.4.2/pitfight/README.md).

## Small changes

- Flattened resolution frames, reused payment witnesses and borrowed viewer
  projections, skipped unrelated trigger listeners on casts/draws/departures,
  and moved wide-board stress sentinels into PR CI.
  [#1304](https://github.com/manabot-community/manabot/pull/1304),
  [#1308](https://github.com/manabot-community/manabot/pull/1308),
  [#1326](https://github.com/manabot-community/manabot/pull/1326),
  [#1331](https://github.com/manabot-community/manabot/pull/1331),
  [#1333](https://github.com/manabot-community/manabot/pull/1333)
- Added `scripts/issue_responder.py` for ETag-polled GitHub issue triage and
  batched patch-release coordination.
  [#1359](https://github.com/manabot-community/manabot/pull/1359)
- Froze a Standard evaluation corpus, fed live mana basics into the MDLM
  deckbuilder, and gated search labels on split-half agreement with roster
  evidence sampling.
  [#1155](https://github.com/manabot-community/manabot/pull/1155),
  [#1346](https://github.com/manabot-community/manabot/pull/1346),
  [#1354](https://github.com/manabot-community/manabot/pull/1354)
