# v0.4.1

Play a Pitfight battle in Academy, or open a public 17Lands replay to see what
Manabot would play. Pitfight hosts can choose their own card pool and open
both players' build lists. Managym adds 358 card definitions, including cube
staples and their lands, and makes large mana choices easier to play through.

## Play Pitfight in Academy or embed it in your app

- Pick **Pitfight** in Academy and choose **Round 1** or **Carryover**. Edit
  your opening hand and three basics, choose to play or draw, and face the
  built-in Heuristic with the standalone `managym[academy]` install. History
  and Replay show the battle's result, surviving Treasures, poison and revealed
  Upgrades. Unrevealed opposing Upgrades stay private through game end.
  [#1151](https://github.com/manabot-community/manabot/pull/1151),
  [#1157](https://github.com/manabot-community/manabot/pull/1157)
- Run a seeded 1v1 battle from two submitted builds in Rust or with the
  `managym-pitfight-wasm` WebAssembly and TypeScript package. Both use the same
  snapshot format and default to the 250-card Crucible pool and closed build
  lists. The WASM API accepts Scryfall printing IDs and tracks individual
  submitted cards across zones, with a separate view for each seat. A host can
  use the battle result to carry Treasures, poison and revealed Upgrades into
  the next round.
  [#1137](https://github.com/manabot-community/manabot/pull/1137),
  [#1145](https://github.com/manabot-community/manabot/pull/1145),
  [#1153](https://github.com/manabot-community/manabot/pull/1153)
- Bring your own pool from Managym's supported non-Conspiracy catalog using
  `CardPool` in Rust or `cardPool` in WASM. Pool entries accept Oracle IDs,
  catalog names and combined face names. The pool governs starting hands,
  sideboards and Upgrade targets. Each player still submits three starting
  basics separately. [#1180](https://github.com/manabot-community/manabot/pull/1180)
- Set `DecklistDisclosure::Open` in Rust or `buildVisibility: "open"` in WASM
  to share both submitted main and sideboard lists as card counts. In WASM,
  read them from `viewerState(seat).buildLists`. The main counts include the
  three starting basics, so both players can infer the opponent's starting
  hand. Individual card instances, printings and submission order stay out of
  the lists. Face-down Upgrades and their chosen names stay private through
  game end in either mode. [#1180](https://github.com/manabot-community/manabot/pull/1180)

## Ask Manabot about a replay

- Open **Ask** in Academy and paste a public 17Lands game or draft link.
  At supported decisions, a registered policy can show move probabilities,
  an estimated score and a continuation line. Compatible policies also offer
  optional search with a decision budget capped at 10 seconds. Replays with
  unsupported cards remain watchable and identify where analysis is
  unavailable. [#1134](https://github.com/manabot-community/manabot/pull/1134)
- In **Replay**, switch from **Step** to **Animate** to follow recorded
  actions through card movement, targeting, combat and life changes. The
  win-estimate chart follows the playhead as the replay advances.
  [#1105](https://github.com/manabot-community/manabot/pull/1105),
  [#1144](https://github.com/manabot-community/manabot/pull/1144)

## Build with more cube cards and mechanics

- Build with 30 more lands, including fetches, surveil lands, Triomes and
  original duals. Cast Adventures and play cards with emerge, impending,
  bestow and offspring, including Crabomination, Overlord of the Balemurk
  and Springheart Nantuko.
  [#1107](https://github.com/manabot-community/manabot/pull/1107),
  [#1124](https://github.com/manabot-community/manabot/pull/1124),
  [#1147](https://github.com/manabot-community/manabot/pull/1147),
  [#1167](https://github.com/manabot-community/manabot/pull/1167)
- Exert Glorybringer as it attacks, earn the city's blessing with ascend,
  and venture through the three Adventures in the Forgotten Realms dungeons.
  Academy shows the city's blessing, venture progress and inspectable
  companions beside the players' nameplates. Take your companion from its
  card when the action is available.
  [#1146](https://github.com/manabot-community/manabot/pull/1146),
  [#1169](https://github.com/manabot-community/manabot/pull/1169),
  [#1171](https://github.com/manabot-community/manabot/pull/1171)
- Choose multi-color mana one unit at a time. Coalition Relic with 28
  charges now offers at most five choices at each step while keeping all
  35,960 final splits reachable. Manual payment also stays open for
  Krark-Clan Ironworks sacrifices while paying for Chromatic Sphere, so you
  can reach the trigger-ordering prompt.
  [#1168](https://github.com/manabot-community/manabot/pull/1168),
  [#1173](https://github.com/manabot-community/manabot/pull/1173)
- For repeatable mana costs such as Intrepid Adversary's, choose how many
  times to pay or decline before picking mana sources. Each offered count
  is affordable, and choosing one commits the whole payment.
  [#1179](https://github.com/manabot-community/manabot/pull/1179)
- Cards chosen for delve stay in the graveyard until payment completes, then
  go into exile together. Delving seven cards for Treasure Cruise now triggers
  Laelia, the Blade Reforged once.
  [#1177](https://github.com/manabot-community/manabot/pull/1177)

## Operational notes

- Start an installed Academy with `uv run --no-project managym academy`
  and open `/?pitfight=round1` for the preset battle. To serve Academy in
  replay-analysis mode, set `ACADEMY_MODE=ask` when starting the server.
  This directs visitors to `/ask` and disables live play and watch.
  [#1151](https://github.com/manabot-community/manabot/pull/1151),
  [#1134](https://github.com/manabot-community/manabot/pull/1134)
- Download the Pitfight WASM archive and checksum from the GitHub release.
  Run `shasum -a 256 -c SHA256SUMS.txt` or `sha256sum -c SHA256SUMS.txt`
  before installing the archive with npm. For competitive multiplayer, keep
  the match and full replay on a trusted host and send each player only
  their own `viewerState(seat)`.
  [WASM archive](https://github.com/manabot-community/manabot/releases/download/v0.4.1/managym-pitfight-wasm-0.4.1.tgz),
  [SHA-256 checksum](https://github.com/manabot-community/manabot/releases/download/v0.4.1/SHA256SUMS.txt),
  [Pitfight WASM quick start](https://github.com/manabot-community/manabot/blob/v0.4.1/pitfight/README.md)
- For additional printings in custom WASM pools, use `printingMap` to map each
  Scryfall printing ID to its Oracle ID. Keep the original builds and any
  `printingMap` alongside the replay for `fromReplayJson`.
  Replay restore reads build visibility from the saved game.
  [#1180](https://github.com/manabot-community/manabot/pull/1180)
- Early Pitfight snapshots with synthetic Upgrades under
  `format.seats[].command` require the build that wrote them to verify or
  resume. New snapshots store physical Conspiracy cards under
  `player_configs[].command`. Sampling now waits until the viewer can see
  every opposing command-zone card. Use an exact restore to resume from a
  snapshot while an opposing agenda is still hidden.
  [#1157](https://github.com/manabot-community/manabot/pull/1157),
  [#1162](https://github.com/manabot-community/manabot/pull/1162)
- For Limited decks, pass `minimum_deck_size=40` to `managym.GameSetup` so
  Yorion can qualify as a companion with a 60-card deck. The default minimum
  is 60. Integrations that automate mana splits should read fresh offers after
  each color choice. [#1171](https://github.com/manabot-community/manabot/pull/1171),
  [#1173](https://github.com/manabot-community/manabot/pull/1173)
- Integrations that automate repeatable mana payments should handle the count
  prompt before selecting sources. Use the writing build to resume a game
  saved mid-payment with the old serialized `repeats` field.
  [#1179](https://github.com/manabot-community/manabot/pull/1179)

## Small changes

- Autumn's Veil protects your creatures from blue and black spells already on
  the stack, blocks retargeting to protected creatures, and covers lands that
  become creatures later that turn.
  [#1174](https://github.com/manabot-community/manabot/pull/1174)
- Springleaf Drum choices during improvise use the same offers in live play,
  policy input and restored games.
  [#1178](https://github.com/manabot-community/manabot/pull/1178)
- Investigate triggers fire once per investigation, including when Academy
  Manufactor replaces Clue creation. Copies cast from exile trigger
  Ghost-Spider's spell ability, while Prosper counts physical cards.
  [#1159](https://github.com/manabot-community/manabot/pull/1159),
  [#1109](https://github.com/manabot-community/manabot/pull/1109),
  [#1161](https://github.com/manabot-community/manabot/pull/1161)
- Priority and mana checks skip repeated work on quiet boards and token-heavy
  boards. Wide retarget menus reuse the legal candidate list for each part of
  the spell or ability. [#1165](https://github.com/manabot-community/manabot/pull/1165),
  [#1156](https://github.com/manabot-community/manabot/pull/1156),
  [#1150](https://github.com/manabot-community/manabot/pull/1150)
- Compiled CUDA policies declare dynamic shapes per forward pass. The new
  forwards use a fresh compile-cache key.
  [#1129](https://github.com/manabot-community/manabot/pull/1129)
- manabot.gg has a new layout with a widescreen recording of Academy self-play
  and its moving win-estimate chart.
  [#1144](https://github.com/manabot-community/manabot/pull/1144),
  [#1154](https://github.com/manabot-community/manabot/pull/1154)
