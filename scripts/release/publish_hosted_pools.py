#!/usr/bin/env python3
"""Publish compact held-out 17Lands trophy and Sealed pools for hosted Academy play.

Reads frozen pool corpora from ``experiments/data.manifest.json`` (cached under
``~/.cache/manabot/sha256``), filters to playable ``held_out`` decks, uploads
compact JSON files to the ``manabot-policies`` R2 bucket, and updates
``https://policies.manabot.gg/index.json`` while preserving legacy entries.

    doppler run --project manabot --config prd -- \\
        uv run --no-sync python scripts/release/publish_hosted_pools.py
"""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from urllib.request import Request, urlopen

ROOT = Path(__file__).resolve().parents[2]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from manabot import data  # noqa: E402
import managym  # noqa: E402
from scripts.cards.seventeen_lands import SEALED_CORPUS  # noqa: E402

BUCKET = "manabot-policies"
BASE_URL = "https://policies.manabot.gg"

# Ordered with TLA (trained default) first, then newest release first.
HOSTED_SETS: tuple[tuple[str, str, str, str, str, str], ...] = (
    # (set_code, pool_id, set_name, released_at, policy_fit, manifest_relpath)
    (
        "TLA",
        "held-out",
        "Avatar: The Last Airbender",
        "2025-11-21",
        "trained",
        "experiments/data/mtg409/pools-v2/corpus.json",
    ),
    (
        "FRA",
        "fra",
        "Reality Fracture",
        "2026-10-02",
        "zero_shot",
        "experiments/data/fra/pools-v1/corpus.json",
    ),
    (
        "HOB",
        "hob",
        "The Hobbit",
        "2026-08-14",
        "zero_shot",
        "experiments/data/hob/pools-v1/corpus.json",
    ),
    (
        "MSH",
        "msh",
        "Marvel Super Heroes",
        "2026-06-26",
        "zero_shot",
        "experiments/data/msh/pools-v1/corpus.json",
    ),
    (
        "SOS",
        "sos",
        "Secrets of Strixhaven",
        "2026-04-24",
        "zero_shot",
        "experiments/data/sos/pools-v1/corpus.json",
    ),
    (
        "TMT",
        "tmt",
        "Teenage Mutant Ninja Turtles",
        "2026-03-06",
        "zero_shot",
        "experiments/data/tmt/pools-v1/corpus.json",
    ),
    (
        "ECL",
        "ecl",
        "Lorwyn Eclipsed",
        "2026-01-23",
        "zero_shot",
        "experiments/data/ecl/pools-v1/corpus.json",
    ),
    (
        "SPM",
        "spm",
        "Marvel's Spider-Man",
        "2025-09-26",
        "zero_shot",
        "experiments/data/spm/pools-v1/corpus.json",
    ),
    (
        "EOE",
        "eoe",
        "Edge of Eternities",
        "2025-08-01",
        "zero_shot",
        "experiments/data/eoe/pools-v1/corpus.json",
    ),
    (
        "FIN",
        "fin",
        "Final Fantasy",
        "2025-06-13",
        "zero_shot",
        "experiments/data/fin/pools-v1/corpus.json",
    ),
    (
        "TDM",
        "tdm",
        "Tarkir: Dragonstorm",
        "2025-04-11",
        "zero_shot",
        "experiments/data/tdm/pools-v1/corpus.json",
    ),
    (
        "DFT",
        "dft",
        "Aetherdrift",
        "2025-02-14",
        "zero_shot",
        "experiments/data/dft/pools-v1/corpus.json",
    ),
    (
        "FDN",
        "fdn",
        "Foundations",
        "2024-11-15",
        "zero_shot",
        "experiments/data/mtg540/pools-v1/corpus.json",
    ),
    (
        "VOW",
        "vow",
        "Innistrad: Crimson Vow",
        "2021-11-19",
        "zero_shot",
        "experiments/data/vow/pools-v1/corpus.json",
    ),
)


def _r2_env() -> tuple[str, dict[str, str]]:
    account = os.environ.get("R2_ACCOUNT_ID", "").strip()
    key_id = os.environ.get("R2_ACCESS_KEY_ID", "").strip()
    secret = os.environ.get("R2_SECRET_ACCESS_KEY", "").strip()
    if not (account and key_id and secret):
        raise SystemExit(
            "Missing R2 credentials. Run under "
            "`doppler run --project manabot --config prd -- ...`"
        )
    env = dict(os.environ)
    env["AWS_ACCESS_KEY_ID"] = key_id
    env["AWS_SECRET_ACCESS_KEY"] = secret
    env["AWS_DEFAULT_REGION"] = "auto"
    return f"https://{account}.r2.cloudflarestorage.com", env


def _put_r2(
    endpoint: str,
    env: dict[str, str],
    *,
    key: str,
    body: bytes,
    cache_control: str,
) -> None:
    with tempfile.NamedTemporaryFile(delete=False) as tmp:
        tmp.write(body)
        tmp_path = Path(tmp.name)
    try:
        subprocess.run(
            [
                "aws",
                "s3api",
                "put-object",
                "--endpoint-url",
                endpoint,
                "--bucket",
                BUCKET,
                "--key",
                key,
                "--body",
                str(tmp_path),
                "--content-type",
                "application/json",
                "--cache-control",
                cache_control,
            ],
            env=env,
            check=True,
            stdout=subprocess.DEVNULL,
        )
    finally:
        tmp_path.unlink(missing_ok=True)


def _fetch_live_index() -> dict:
    req = Request(
        f"{BASE_URL}/index.json",
        headers={"User-Agent": "manabot-release", "Cache-Control": "no-cache"},
    )
    with urlopen(req, timeout=15) as resp:
        return json.loads(resp.read().decode("utf-8"))


def sealed_payload(cache_dir: Path, entry: data.DataFile) -> bytes:
    """Remove event identifiers without binding the sample to a card catalog."""
    sealed = (cache_dir / entry.sha256).read_bytes()
    if hashlib.sha256(sealed).hexdigest() != entry.sha256:
        raise SystemExit("Cached Sealed pools differ from the frozen manifest.")
    corpus = json.loads(sealed)
    if corpus["event_type"] != "Sealed" or corpus["split"] != "held_out":
        raise SystemExit("Expected held-out Sealed pools.")
    # Leave event identifiers and timestamps in the private freeze.
    for code, population in corpus["sets"].items():
        population["pools"] = [{"cards": row["cards"]} for row in population["pools"]]
        print(f"{code:4s} -> {len(population['pools']):4d} Sealed pools")
    return json.dumps(corpus, separators=(",", ":"), sort_keys=True).encode()


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dry-run", action="store_true")
    args = parser.parse_args()

    manifest = data.load_manifest(data.MANIFEST)
    cache_dir = (
        Path(os.environ.get("MANABOT_CACHE_DIR", "~/.cache/manabot")).expanduser()
        / "sha256"
    )
    index = _fetch_live_index()

    endpoint, env = ("", {}) if args.dry_run else _r2_env()

    legacy_entries = [
        item
        for item in (index.get("deck_pools") or ())
        if isinstance(item, dict) and item.get("id") == "tla-trophies-v2"
    ]
    hosted_entries: list[dict] = []

    for code, pool_id, set_name, released_at, policy_fit, relpath in HOSTED_SETS:
        entry = manifest.files[relpath]
        src = cache_dir / entry.sha256
        if not src.is_file():
            raise SystemExit(
                f"Missing cached corpus for {code}: {src}. "
                f"Fetch with `manabot.data fetch {relpath}`."
            )
        raw = json.loads(src.read_text(encoding="utf-8"))
        compact_pools = []
        for item in raw.get("pools") or ():
            if not isinstance(item, dict) or item.get("split") != "held_out":
                continue
            cards = item.get("cards") or {}
            human_build = item.get("human_build") or {}
            if managym.unsupported_cards([*cards, *human_build]):
                continue
            compact_pools.append(
                {
                    "id": item.get("id", "trophy"),
                    "split": "held_out",
                    "human_build": human_build,
                    "cards": cards,
                }
            )
        if not compact_pools:
            raise SystemExit(f"No playable held_out decks found for {code}.")
        payload = json.dumps(
            {"schema_version": 1, "expansion": code, "pools": compact_pools},
            separators=(",", ":"),
            sort_keys=True,
        ).encode("utf-8")
        digest = hashlib.sha256(payload).hexdigest()
        slug = f"{code.lower()}-trophies-heldout"
        key = f"pools/{slug}/{digest}.json"
        url = f"{BASE_URL}/{key}"
        print(
            f"{code:4s} -> {len(compact_pools):4d} decks ({len(payload) / 1024:6.1f} KiB) {key}"
        )
        if not args.dry_run:
            _put_r2(
                endpoint,
                env,
                key=key,
                body=payload,
                cache_control="public, max-age=31536000, immutable",
            )
        hosted_entries.append(
            {
                "id": slug,
                "pool_id": pool_id,
                "set_code": code,
                "set_name": set_name,
                "format": "Premier Draft",
                "source": "17lands",
                "released_at": released_at,
                "policy_fit": policy_fit,
                "count": len(compact_pools),
                "name": f"17Lands {code} Trophies (Held-out)",
                "description": f"{len(compact_pools)} held-out 7-win 17Lands Premier Draft {set_name} ({code}) decks.",
                "url": url,
                "sha256": digest,
                "size_bytes": len(payload),
                "default_split": "held_out",
                "default_decklists": "open",
                "hosted": True,
            }
        )

    payload = sealed_payload(cache_dir, manifest.files[SEALED_CORPUS])
    digest = hashlib.sha256(payload).hexdigest()
    key = f"pools/sealed-heldout/{digest}.json"
    print(f"Sealed ({len(payload) / 1024:.1f} KiB) {key}")
    if not args.dry_run:
        _put_r2(
            endpoint,
            env,
            key=key,
            body=payload,
            cache_control="public, max-age=31536000, immutable",
        )
    index["sealed_pools"] = {
        "url": f"{BASE_URL}/{key}",
        "sha256": digest,
        "size_bytes": len(payload),
    }
    index["updated_at"] = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    index["deck_pools"] = [*legacy_entries, *hosted_entries]
    index_bytes = (json.dumps(index, indent=2) + "\n").encode("utf-8")
    if args.dry_run:
        print(f"DRY RUN: would upload index.json ({len(index_bytes):,} bytes)")
    else:
        _put_r2(
            endpoint,
            env,
            key="index.json",
            body=index_bytes,
            cache_control="public, max-age=60",
        )
        print(f"Published {len(hosted_entries)} hosted pools + updated index.json.")


if __name__ == "__main__":
    main()
