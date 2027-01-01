# Fly deploy

Manabot's public website runs on Fly.io behind Cloudflare DNS,
following the kata/loopflow deployment pattern:

- **fantasia-website** — the manabot.gg site (`website/`), a FastHTML app serving the blog.
  Serves `manabot.gg` (canonical); `etudefantasia.com`,
  `etudefantasia.gg`, and all `www.` variants 301 onto it.
- **academy-play** — hosted Academy at [play.manabot.gg](https://play.manabot.gg).
  Play a 40-card Limited deck from one of 14 sets, import a deck by URL or
  pasted list, or choose a 60-card preset. Games use open decklists. Under
  **Opponent**, choose **Neural** (default) or **Neural + Search**.
  After a game, inspect both
  decklists, review decisions with the neural policy, or select
  **Play on from here** to try another line.

```bash
deploy/academy-fly.sh deploy                                # manabot.gg site
ACADEMY_FLY_APP=academy-play deploy/academy-fly.sh deploy   # play.manabot.gg
deploy/academy-fly.sh dns                                   # sync Cloudflare records
deploy/academy-fly.sh health                                # check every domain
```

The Fly app belongs to the `personal` organization. `fantasia-website`
serves the project site (`manabot.gg`) and keeps its existing Fly app
identifier; legacy website hosts redirect to `manabot.gg` with status 301,
preserving encoded paths and query strings. The Doppler project is `manabot`.

## Hosted Academy

[`deploy/play/fly.toml`](play/fly.toml) keeps one `shared-cpu-2x` Machine with
4 GB RAM running in `sjc`. The deploy script passes `--ha=false` so WebSocket
and HTTP requests reach the same in-memory games. Concurrent games share a
cached CPU policy evaluator.

The 3 GB Fly volume `academy_data` mounts at `/data` and survives deploys.
It holds SQLite game traces in `/data/traces/play.sqlite`, Scryfall card art
in `/data/card-art`, and cached hosted policies and deck pools in `/data/cache`.

The [play Dockerfile](play/Dockerfile) builds the Svelte SPA separately.
In `ACADEMY_MODE=hosted`, `managym/academy/site.py` reads
`ACADEMY_FRONTEND_DIR=/app/frontend` to serve that layer. UI edits rebuild
the SPA and Python edits repack the affected wheel. Both reuse the cached
Rust build on a warm builder.

### Publish or update the 17Lands pools

[`publish_hosted_pools.py`](../scripts/release/publish_hosted_pools.py) reads
the 14 frozen corpora listed in `HOSTED_SETS` by digest from
`~/.cache/manabot/sha256` (or `$MANABOT_CACHE_DIR/sha256`). It keeps playable
held-out Premier Draft trophy pools and their human decklists. TLA is the
default set. The separate Sealed corpus contains 100 held-out events per set
for 13 sets. The VOW public Sealed file returned 404. SPM uses Arena's OM1.

Restore the frozen Sealed inventory before previewing a release.

```bash
doppler run -p manabot -c prd -- uv run --no-sync python -m manabot.data fetch experiments/data/sealed/held-out
```

[`freeze_sealed.py`](../scripts/cards/freeze_sealed.py) records source URLs, dates
and SHA-256 hashes from the [17Lands public dumps](https://www.17lands.com/public_datasets)
([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)). The original downloads
stay under `~/.cache/manabot/17lands/<expansion>/Sealed/`. Each event must have
at least two games and identical combined main and sideboard counts across
all games, including basics. The freeze uses the trophy corpus's salted
held-out ranking, independent of wins and card support. The stored name map
preserves the correspondence between Arena and printed card names.

From the repository root, preview the deck counts and upload sizes. Once all
14 sets appear, run the second command with the AWS CLI installed to publish.

```bash
uv run --no-sync python scripts/release/publish_hosted_pools.py --dry-run
doppler run --project manabot --config prd -- \
  uv run --no-sync python scripts/release/publish_hosted_pools.py
```

The publisher uploads one trophy file per set and one Sealed file without
event IDs or game dates to the `manabot-policies` R2 bucket, then updates
[policies.manabot.gg/index.json](https://policies.manabot.gg/index.json).
The server verifies the Sealed digest and filters unsupported cards only when
dealing. Check `sealed_count` on each available set at `/api/deck-pools`.
The running server caches the pool list in memory. Allow 60 seconds for the
index cache to expire, then restart or redeploy Academy between games.
Run `ACADEMY_FLY_APP=academy-play deploy/academy-fly.sh logs` and confirm
that the `Hosted deck pools loaded` message reports 14 pools.

## DNS and certificates

Cloudflare is the DNS authority; certificates are issued by Fly. Each
hostname carries three records (the loopflow.studio pattern): a proxied
CNAME to the app's unique Fly alias, a DNS-only `_acme-challenge` CNAME so
Fly can renew certificates behind the Cloudflare proxy, and a
`_fly-ownership` TXT record. `deploy/academy-dns.py` holds the desired state
and syncs it idempotently; the hostname → app/alias table at the top of
that file is the contract. New hostname: `flyctl certs add`, copy the
alias `flyctl certs setup` prints into the table, run
`deploy/academy-fly.sh dns`.

## Secrets

The Cloudflare API token and zone IDs live in Doppler under `manabot/prd`
(`doppler secrets --project manabot --config prd --only-names`). Nothing
secret is stored in this repository, and the Fly apps currently need no
runtime secrets.

`manabot/prd` contains the five Cloudflare entries needed for these domains
and `NAMECHEAP_API_USER` / `NAMECHEAP_API_KEY` for registrar DNS management. The separate `etude` project still owns experiment-system credentials;
do not rename it or copy those credentials into the deployment project. Frozen
S3 receipts and wandb history retain their existing names.

## Cost

Both apps keep one Machine running. Keep total spend, including the Academy
volume, within the studio's $100/month automation budget (see kata/deploy/COSTS.md).

## Domain cutover

Namecheap remains the registrar; Cloudflare hosts DNS. Add each purchased domain
to the same Cloudflare account, preserve any existing DNS records (including
mail and verification records), then set Namecheap Custom DNS to the exact
nameservers Cloudflare assigns that zone. Do not use Namecheap URL forwarding.
For `manabot.gg`, store `CLOUDFLARE_ZONE_ID_MANABOT_GG` in `manabot/prd`.

Add Fly certificates and publish the new DNS records before deploying the
redirects. Verify Cloudflare reports an active zone, HTTPS works on the new
website host, and Fly certificates are ready. Only then deploy the app and
verify legacy nested URLs and query strings. Keep the old domains and their
certificates for redirects.
