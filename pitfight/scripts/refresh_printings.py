"""From repo root, run uv run --no-project pitfight/scripts/refresh_printings.py [default-cards.jsonl.gz]."""

import gzip
import json
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
from scripts.cards.refresh_printings import resolve_bulk  # noqa: E402

DATA = ROOT / "pitfight/data"


def refresh(bulk: Path, pool: list[dict]) -> None:
    ids = {card["oracleId"] for card in pool}
    ids.update(line.split("\t")[0] for line in (DATA / "extras.tsv").read_text().splitlines())
    rows = {}
    with gzip.open(bulk) as cards:
        for line in cards:
            card = json.loads(line)
            if card.get("oracle_id") in ids and "paper" in card["games"]:
                rows[card["id"]] = card["oracle_id"]
    if missing := ids.difference(rows.values()):
        raise ValueError(f"Missing paper printings for {missing}")
    (DATA / "printings.tsv").write_text(
        "".join(f"{key}\t{rows[key]}\n" for key in sorted(rows))
    )


if __name__ == "__main__":
    pool = subprocess.check_output(
        ["cargo", "run", "--locked", "--example", "pool"], cwd=ROOT / "pitfight"
    )
    refresh(resolve_bulk(Path(sys.argv[1]) if len(sys.argv) > 1 else None), json.loads(pool))
