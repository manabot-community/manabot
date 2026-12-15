# Standard tournament corpus + managym census — research (2026-12-15)

## Answer so far

On an 88-deck sample (six events, 14 Nov – 14 Dec 2026), **8 decks (9.1%; 8.0% of
tier-weighted mass) admit into managym today** — all Mono-Green / Selesnya
Landfall-Aggro. ≤1 missing card: 13.6% / 12.5%. ≤2: 30.7% / 32.4%. ≤4: 68.2%.
With sideboards, 1 deck of 88 admits.

Every one of the 62 distinct missing maindeck cards I could place is from a set
that **rotates out on 2027-01-29** (WOE, LCI, MKM, OTJ, BIG, BLB, DSK): Verges,
fast lands, Torch the Tower, Pawpatch Recruit, Nurturing Pixie, Deadly Cover-Up…
The coverage roadmap deliberately targets the post-rotation survivor pool, so the
census measures a format with six weeks to live.

Greedy unlock on the sample (weighted mass playable after N cards):
5 → 31%, 11 → 46%, 16 → 57%, 23 → 71%, 38 → 89%, 62 → 100%.
First batches: {Hushwood Verge, Pawpatch Recruit}; {Inspiring Vantage, Nurturing
Pixie, Torch the Tower}; {Floodfarm Verge, Steamcore Scholar}; {Spirebluff
Canal}; {Get Lost, Gloomlake Verge, No More Lies}. Lands alone unlock little
(11% total) — decks miss a land *and* spells.

Sample numbers are a probe, not the census: 16 decks per event, top finishers
only, catalog from a sibling build (below).

## Observed

**Sources**
- MTGTop8 works end to end with plain HTTP. `robots.txt`: only `/compare`
  disallowed, `Crawl-delay: 5`.
  - `POST /search` (`format=ST`, `compet_check[P|M|C|R]=1`, `date_start=dd/mm/yyyy`,
    `current_page`) → 25 rows/page: event id, deck id, archetype label, player,
    event name, stars, date; total in "N decks matching".
  - `GET /event?e=<id>&f=ST` → player count, date, source link, deck ids.
  - `GET /mtgo?d=<deck>` → plain text `N Name` lines, `Sideboard` divider.
  - Labels are archetype names ("Dimir Control", "Jund Sacrifice", "Boros Momo");
    colour pair is derivable from the name or the list.
- Deck counts since 2026-11-01: P 111, M 80, C 823, R 480 (≈1,500).
  At 5 s/request that is ~2 h one time; P+M+C only ≈ 85 min. Cache every response.
- Level → tier is not one-to-one:
  - P since September = only Magic World Championship 32 (Atlanta, 14 Nov, 111 decks).
  - M mixes MTGO Showcase Challenge, RC (Super) Qualifier, Championship Week
    Finals, Magic Spotlight: Fracture (Beijing), its side "Cup" events, and
    Champions Cup Premium Qualifiers. Needs event-name rules on top of level.
  - C = MTGO Challenge 16/32 (+ some Showcase Qualifiers). R = MTGO League + locals/RCQs.
  - No Regional Championship appeared at P or M since September.
- Melee: `melee.gg/Decklist/TournamentSearch` → 403 to a scripted client.
- MTGGoldfish metagame page and mtgo.com/decklists return 200; not parsed.
- Scryfall per-card search rate-limited after ~23 calls. Use the bulk file the
  repo already caches (`scripts/cards/refresh_printings.py` →
  `.cache/scryfall/default-cards.jsonl.gz`) for Oracle IDs, sets and legality.

**managym**
- `managym.admit_decklists([(label, managym.Decklist(text))])` is the exact
  playability oracle: raises `DeckImportError` whose `decklists[label].issues`
  carry `code: unknown` + `card_name` per missing card. It agreed with a
  name-set match on 88/88 sample decks. `Deck` has `main` and `sideboard`.
- Catalog used: 4,933 eligible of 5,263 definitions, from the `ask-a-bot`
  sibling checkout's built extension (merge-base `381d96ca2e`, vs this branch's
  `eae748447a`). This checkout has no venv or built extension yet.
- Existing precedent to copy: `scripts/cards/cube_staples.py` (dated capture with
  URL+sha256 receipts, replayable archive under `.lf/wave/coverage/research/`),
  `scripts/cards/refresh_trophy_corpus.py` + `manabot.data` +
  `experiments/data.manifest.json` (frozen corpus in R2, committed name fixture),
  `manabot/pools.py` `PoolCorpus` (pydantic schema with provenance block).
- Coverage targets: `.lf/wave/coverage/targets.tsv` lists the 14 surviving
  Standard sets; rotating sets are not targets. Gloomlake Verge and Torch the
  Tower are already in `targets/cube-staples.tsv`.

## Inferred

- Star Trek (TRK) became legal between 14 and 21 Nov: a 21 Nov Showcase list
  plays Captain James T. Kirk and The Naked Time. So Worlds — the only 4x
  event — is one set stale. Release date not checked against a primary source.
- Missing-card set membership for 39 of 62 names is from memory, not Scryfall
  (rate limit). "Kili the Resourceful" (1 deck) is unplaced — possibly a HOB card
  that is not admitted.
- "Bo1 first" can only mean "score the maindeck": every source is Bo3 play.

## What would break this

- A local build at HEAD admitting materially more or fewer cards than the
  sibling build.
- The full corpus (leagues, rank 17+ finishers) shifting archetype shares away
  from the top-16 sample.
- Post-rotation Standard (Nauctis, 29 Jan 2027) keeping these archetypes alive
  with replacements — then survivor-only shells matter more than this census.

## Proposed shape

- `scripts/standard/corpus.py capture|census` (stdlib + curl-free urllib under
  uv Python): capture writes raw pages + a receipts file; census is pure and
  offline over the frozen corpus.
- Corpus JSON, outside `managym`, published through `manabot.data` under
  `experiments/data/standard/corpus-v1/`: provenance (captured_at, window,
  source URLs + sha256, tier rules), `events[] {id, name, date, players, level,
  tier, weight}`, `decks[] {id, event, player, rank, archetype, colors, main,
  sideboard, list_hash, duplicate_of}`. Dedup by exact maindeck hash keeps every
  appearance's weight on the canonical list; near-duplicates (≤N cards apart
  within an archetype) cluster under one representative.
- Census report columns: today, and "survives rotation" (deck has no card whose
  every Standard-legal printing rotates).

## Open questions

1. Which format does the gate target — today's Standard (dead 29 Jan) or the
   post-rotation pool? Best guess: capture today's metagame, report both columns,
   and do not commission rotating staples beyond those already in `cube-staples`.
2. Window: post-TRK only (≥ ~20 Nov; loses Worlds) or since 1 Nov with Worlds at
   4x? Best guess: since 1 Nov, with a post-TRK column.
3. Leagues at 0.25x or out? Best guess: include at 0.25x (480 cheap lists that
   widen archetype coverage).
4. Is 8% of the metagame, one archetype family, enough for a warm-start probe?
   Best guess: yes for a mirror/near-mirror smoke; a real Standard gauntlet needs
   the ~16-card batch (57%).
