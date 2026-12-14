"""Capture and replay the dated cube staples inventory."""

import argparse
from collections import Counter
from datetime import UTC, date, datetime
import gzip
import hashlib
import json
from pathlib import Path
from urllib.parse import urlencode
from urllib.request import Request, urlopen

if __package__:
    from .coverage_records import NONDECK, OracleNames
    from .limited_sheets import printings
else:
    from coverage_records import NONDECK, OracleNames
    from limited_sheets import printings

CUBES = {
    "samp": ("c87a14f1-d924-4777-9d12-5c50ee9b1ac6", "samp", "samp6"),
    "gaelaria": ("ed9ab7f6-c41d-4bfd-8c63-de98e9f0e276", "sealed", "jacklionheart"),
    "lsv": ("a525ebe1-c9c0-471c-aca3-772f91bf4145", "LSVCube", "LSVCube"),
}
API = "https://cubecobra.com/cube/api"
ARCHIVE = Path(".lf/wave/coverage/research/cube-staples-2026-12")


def download(url, receipts):
    request = Request(url, headers={"User-Agent": "Manabot/1.0 (+https://manabot.gg)"})
    with urlopen(request, timeout=60) as response:
        data = response.read()
        receipts.append({"url": url, "sha256": hashlib.sha256(data).hexdigest()})
        return (
            gzip.decompress(data)
            if response.headers.get("Content-Encoding") == "gzip"
            else data
        )


def timestamp(ms):
    return datetime.fromtimestamp(ms / 1000, UTC).isoformat(timespec="milliseconds")


def cube_history(slug, start):
    cube_id, _, _ = CUBES[slug]
    receipts = []
    cube = json.loads(download(f"{API}/cubeJSON/{cube_id}", receipts))
    if (cube["id"], cube["shortId"], cube["owner"]["username"]) != CUBES[slug]:
        raise ValueError(f"Unexpected cube identity for {slug}")
    logs = []
    query = {"limit": 100, "includeChanges": "true"}
    seen = set()
    while True:
        url = f"{API}/history/{cube_id}?{urlencode(query)}"
        page = json.loads(download(url, receipts))
        if page["cubeId"] != cube_id:
            raise ValueError(f"Wrong history for {slug}")
        logs.extend(page["changelogs"])
        cursor = page.get("nextCursor")
        if not cursor or timestamp(logs[-1]["date"])[:10] < start:
            break
        if cursor in seen:
            raise ValueError(f"Repeated cursor for {slug}")
        seen.add(cursor)
        query["cursor"] = cursor
    return cube, logs, receipts


def normalize(cube, logs, receipts, start):
    # Each row is one slot. A row's quantity can describe other rows too.
    board = [card["cardID"] for card in cube["cards"]["mainboard"]]
    if len(board) != cube["cardCount"]:
        raise ValueError("Mainboard count mismatch")
    expected = cube["version"]
    events = []
    gaps = []
    anchor = expected
    for log in logs:
        at = timestamp(log["date"])
        version = log.get("cubeVersion")
        if version is None and "version" in log["changes"]:
            version = log["changes"]["version"] + 1
        if version is not None and version != expected:
            gaps.append(
                f"Between v{version} ({at}) and v{anchor}, log count implies v{expected} instead of v{version}"
            )
        if at[:10] < start:
            break
        if version is not None:
            anchor = version
            expected = version
        expected -= 1
        changes = log["changes"].get("mainboard")
        if not changes:
            continue
        added = [card["cardID"] for card in changes.get("adds", [])]
        removed = [row["oldCard"]["cardID"] for row in changes.get("removes", [])]
        for key, field in (("swaps", "card"), ("edits", "newCard")):
            for row in changes.get(key, []):
                old, new = row["oldCard"]["cardID"], row[field]["cardID"]
                if old != new:
                    removed.append(old)
                    added.append(new)
        if added or removed:
            event = dict(
                at=at, version=version, id=log["id"], added=added, removed=removed
            )
            # Two unversioned writes 67 ms apart, one extra log between
            # v3064 and v3071. Keep the disputed addition as evidence only.
            if log["id"] == "f9c029d0-9cf2-4da1-a17b-4f0cf200e6a8":
                event["unconfirmed"] = "5a077de0-1893-40d0-a499-ee2e6e2258f1"
                added.remove(event["unconfirmed"])
                gaps.append(
                    f"{at} {log['id']}: unmatched addition {event['unconfirmed']} excluded from replay"
                )
            events.append(event)
    else:
        if expected:
            gaps.append(f"No history before v{expected + 1} back to {start}")
    return dict(
        name=cube["name"],
        id=cube["id"],
        short_id=cube["shortId"],
        owner=cube["owner"]["username"],
        version=cube["version"],
        board=board,
        gaps=gaps,
        oldest_log=timestamp(logs[-1]["date"]) if logs else None,
        receipts=receipts,
        events=events,
    )


def replay(snapshot, end):
    """Yield the closing board and each preceding board through opening."""
    board = Counter(snapshot["board"])
    closing = True
    for event in snapshot["events"]:
        if closing and event["at"][:10] <= end:
            yield None, +board
            closing = False
        board.update(event["removed"])
        board.subtract(event["added"])
        if -board:
            raise ValueError(
                f"{snapshot['name']} v{event['version']}: missing {-board}"
            )
        if not closing:
            yield event, +board
    if closing:
        yield None, +board


def resolve(entries, cards, end):
    """Resolve printing IDs and list names while scanning the bulk file once."""
    ids, facts, paper = {}, {}, {}
    for card in cards:
        oid = card.get("oracle_id")
        if card["layout"] == "reversible_card":
            face_ids = {face.get("oracle_id") for face in card["card_faces"]}
            if len(face_ids) == 1:
                oid = face_ids.pop()
        if not oid:
            continue
        if card["id"] in entries:
            ids[card["id"]] = oid
        if oid not in facts and card["layout"] != "reversible_card":
            facts[oid] = dict(
                name=card["name"],
                layout=card["layout"],
                faces=[face["name"] for face in card.get("card_faces", [])],
                type_line=card.get("type_line", ""),
            )
        if "paper" in card["games"] and card["released_at"] <= end:
            printing = (card["released_at"], card["set"], card["id"])
            if oid not in paper or printing < paper[oid]:
                paper[oid] = printing
    names = OracleNames(
        {oid: row["name"] for oid, row in facts.items()},
        {oid: row["faces"] for oid, row in facts.items()},
    )
    for entry in sorted(entries):
        oid = ids.get(entry) or names.resolve(entry)
        if oid not in facts:
            yield dict(entry=entry, oracle_id=None, reason="unknown_or_ambiguous")
            continue
        row = dict(entry=entry, oracle_id=oid, **facts[oid])
        if row["layout"] in NONDECK:
            row["reason"] = "nondeck_layout"
        elif oid not in paper:
            row["reason"] = (
                "rebalanced_digital_only"
                if row["name"].startswith("A-")
                else "digital_only"
            )
        else:
            released, code, printing_id = paper[oid]
            row["paper"] = dict(released_at=released, set=code, id=printing_id)
        yield row


def json_lines(rows):
    return "".join(
        json.dumps(row, ensure_ascii=False, sort_keys=True, separators=(",", ":"))
        + "\n"
        for row in rows
    )


def fetch(archive, bulk, start, end):
    snapshots = {}
    entries = set()
    for slug in CUBES:
        snapshot = normalize(*cube_history(slug, start), start)
        for _, board in replay(snapshot, end):
            entries.update(board)
        snapshots[slug] = snapshot
        print(slug, len(snapshot["events"]), "events,", len(snapshot["gaps"]), "gaps")
    identities = list(resolve(entries, printings(bulk), end))
    with bulk.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    sources = dict(
        window_start=start,
        window_end=end,
        bulk=dict(sha256=digest, captured=date.today().isoformat()),
        sources={
            slug: dict(name=s["name"], id=s["id"], gaps=s["gaps"])
            for slug, s in snapshots.items()
        },
        excluded_lsv_variants=["PowerLSV", "LSVCubeInit", "LSVRetro"],
    )
    (archive / "snapshots").mkdir(parents=True, exist_ok=True)
    for slug, snapshot in snapshots.items():
        events = snapshot.pop("events")
        header = json.dumps(snapshot, ensure_ascii=False, indent=2)
        lines = ",\n".join(json.dumps(event, separators=(",", ":")) for event in events)
        (archive / "snapshots" / f"{slug}.json").write_text(
            header[:-2] + ',\n  "events": [\n' + lines + "\n  ]\n}\n"
        )
    (archive / "sources.json").write_text(
        json.dumps(sources, ensure_ascii=False, indent=2) + "\n"
    )
    (archive / "identities.jsonl").write_text(json_lines(identities))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["fetch"])
    parser.add_argument("--bulk", type=Path, required=True)
    parser.add_argument("--archive", type=Path, default=ARCHIVE)
    parser.add_argument("--window-start", default="2025-06-14")
    parser.add_argument("--window-end", default="2026-12-14")
    args = parser.parse_args()
    fetch(args.archive, args.bulk, args.window_start, args.window_end)
