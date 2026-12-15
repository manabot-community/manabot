"""Capture and replay the dated cube staples inventory."""

import argparse
from collections import Counter, defaultdict
import csv
from datetime import UTC, date, datetime
import gzip
import hashlib
import html
import io
import json
from pathlib import Path
import re
import subprocess
from urllib.parse import urlencode
from urllib.request import Request, urlopen

if __package__:
    from .coverage_records import MEMBER_FIELDS, NONDECK, OracleNames, read_records
    from .limited_sheets import printings
else:
    from coverage_records import MEMBER_FIELDS, NONDECK, OracleNames, read_records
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
        return gzip.decompress(data) if data.startswith(b"\x1f\x8b") else data


def timestamp(ms):
    return datetime.fromtimestamp(ms / 1000, UTC).isoformat(timespec="milliseconds")


def cube_history(identity, start):
    cube_id, slug, _ = identity
    receipts = []
    cube = json.loads(download(f"{API}/cubeJSON/{cube_id}", receipts))
    if (cube["id"], cube["shortId"], cube["owner"]["username"]) != identity:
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


MTGO = "https://www.mtgo.com/vintage-cube-cardlist"
ARENA = "https://magic.wizards.com/en/news/mtg-arena/arena-powered-cube-draft"
MIRROR = ("4d7736b4-3394-4868-9ad1-92f91a3f75c6", "mtgapc", "lrg123")
# Effective dates and the captures that document them. The rolling MTGO
# page sometimes stayed on an older update even after a league opened.
VINTAGE = [
    ("2025-04-23", "20250514025533"),
    ("2025-06-30", "fin"),
    ("2025-08-20", "20250822005048"),
    ("2025-10-01", "20251012114635"),
    ("2025-12-15", "tla"),
    ("2026-01-28", "20260215023848"),
    ("2026-03-11", "20260324222839"),
    ("2026-05-06", "20260506190812"),
    ("2026-07-01", "20260701231227"),
    ("2026-08-19", "hob"),
    ("2026-10-07", "20261008221402"),
    ("2026-12-09", None),
]
POWERED = [
    ("2025-10-28", "20251023182234"),
    ("2026-01-06", "20260105195256"),
    ("2026-02-10", "20260212200137"),
    ("2026-03-31", "20260402211010"),
    ("2026-06-02", "20260601214857"),
    ("2026-09-08", "20260908203656"),
    ("2026-10-20", "20261021022546"),
    ("2026-12-08", None),
]


def page(url, stamp, receipts):
    if stamp:
        url = f"https://web.archive.org/web/{stamp}id_/{url}"
    return download(url, receipts).decode().split("__NUXT__")[0]


def plain(fragment):
    return " ".join(html.unescape(re.sub("<[^>]*>", "", fragment)).split())


def vintage_tables(source):
    boards = []
    changes = {}
    for table in re.findall(r"<table\b.*?</table>", source, re.S):
        rows = [
            [
                plain(cell)
                for cell in re.findall(r"<t[hd]\b[^>]*>(.*?)</t[hd]>", row, re.S)
            ]
            for row in re.findall(r"<tr\b.*?</tr>", table, re.S)
        ]
        header = [cell.lower() for cell in rows[0]]
        if header in (
            ["color", "card"],
            ["color", "card name"],
            ["cube color id", "card"],
        ):
            boards.append([row[1] for row in rows[1:]])
        elif "in" in header and "out" in header:
            changes = {
                key: [row[header.index(key)] for row in rows[1:]]
                for key in ("in", "out")
            }
    return boards, changes


def vintage_lists(receipts, gaps):
    lists = []
    for at, stamp in VINTAGE:
        if stamp and stamp.isalpha():
            source = page(
                f"https://www.mtgo.com/news/{stamp}-vintage-cube-update", None, receipts
            )
        else:
            source = page(MTGO, stamp, receipts)
            heading = (
                date.fromisoformat(at).strftime("Starting %B %d").replace(" 0", " ")
            )
            if heading not in plain(source):
                raise ValueError(f"Expected MTGO {heading}")
        boards, changes = vintage_tables(source)
        if not changes or any(len(board) != 540 for board in boards):
            raise ValueError(f"Incomplete MTGO tables for {at}")
        if stamp == "hob":
            # October's Through October 6 table supplies the August list.
            board = []
        else:
            if not boards:
                raise ValueError(at)
            board = boards[0]
        if len(boards) == 2 and lists:
            prior = lists[-1]
            if not prior["board"]:
                prior["board"] = boards[1]
                prior["list_url"] = receipts[-1]["url"]
            elif Counter(prior["board"]) != Counter(boards[1]):
                if at != "2025-10-01" or Counter(boards[1]) != Counter(
                    lists[-2]["board"]
                ):
                    raise ValueError(f"Unexpected preceding list for {at}")
                gaps.append(
                    "October 2025 repeats July as its outgoing list. Its swaps match August."
                )
        lists.append(
            dict(
                at=at,
                url=receipts[-1]["url"],
                board=board,
                changes=changes if lists else {},
            )
        )
    return lists


def powered_list(source):
    # The first three updates put OUT first. Prize packs have a separate table.
    changes = {}
    if "Changelog</h" in source:
        table = source.split("Changelog</h", 1)[1].split("</table>", 1)[0]
        headers = [plain(h).lower() for h in re.findall("<th>(.*?)</th>", table, re.S)]
        cells = re.findall(r"<td\b[^>]*>(.*?)</td>", table, re.S)
        changes = {
            key: [plain(line) for line in cell.splitlines() if plain(line)]
            for key, cell in zip(headers, cells, strict=True)
        }
        if changes.keys() != {"in", "out"}:
            raise ValueError("Unexpected Arena changelog")
    # Some rows lack a link or a trailing break. Retain plain text too.
    blocks = re.findall(
        r"<div [^>]*background-image: linear-gradient[^>]*>(.*?)</div>",
        source.split("</article>", 1)[0],
        re.S,
    )
    board = [
        name
        for block in blocks
        for line in re.split(r"<br\s*/?>|\n", block)
        if (name := plain(line))
    ]
    return board, changes


def powered_lists(receipts):
    lists = []
    for version, (at, stamp) in enumerate(POWERED, 1):
        source = page(ARENA, stamp, receipts)
        board, changes = powered_list(source)
        expected = {3: 539, 6: 533, 7: 534}.get(version, 540)
        if (
            len(board) != expected
            or (version >= 3 and not changes)
            or (version >= 6 and f'id="V{version}"' not in source)
        ):
            raise ValueError(f"Unexpected Arena {version}.0 list")
        lists.append(dict(at=at, url=receipts[-1]["url"], board=board, changes=changes))
    return lists


def official_history(name, url, lists, receipts, gaps, start):
    """Encode successive observed lists as the same reverse deltas as CubeCobra."""
    events = []
    board = Counter()
    for version, row in enumerate(lists, 1):
        current = Counter(row["board"] + row.get("supplement", []))
        if not current or "" in current:
            raise ValueError(f"Missing board or name for {row['at']}")
        if row["at"] >= start:
            events.append(
                dict(
                    at=row["at"],
                    version=version,
                    id=row["url"],
                    added=sorted((current - board).elements()),
                    removed=sorted((board - current).elements()),
                )
            )
        board = current
    return dict(
        name=name,
        id=url,
        receipts=receipts,
        gaps=gaps,
        editions=lists,
        board=sorted(board.elements()),
        events=events[::-1],
    )


def resolve(entries, cards, end):
    """Resolve printing IDs and list names while scanning the bulk file once."""
    ids, facts, paper = {}, {}, {}
    aliases = {}
    for card in cards:
        oid = card.get("oracle_id")
        if card["layout"] == "reversible_card":
            face_ids = {face.get("oracle_id") for face in card["card_faces"]}
            if len(face_ids) == 1:
                oid = face_ids.pop()
        if not oid:
            continue
        # The Arena 1.0 mirror names the MKM printing, not the Mystery
        # Booster playtest card with the same name.
        if card.get("name") == "Pick Your Poison" and card["set"] == "mkm":
            ids[card["name"]] = oid
        if card.get("lang") == "en":
            for part in [card, *card.get("card_faces", [])]:
                if part.get("printed_name") in entries:
                    aliases.setdefault(part["printed_name"], set()).add(oid)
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
    deck = {oid: row for oid, row in facts.items() if row["layout"] not in NONDECK}
    names = OracleNames(
        {oid: row["name"] for oid, row in deck.items()},
        {oid: row["faces"] for oid, row in deck.items()},
    )
    for entry in sorted(entries):
        name = (
            entry.replace("Ã³", "ó")
            .replace("Ã»", "û")
            .replace("Ã\xad", "í")
            .replace("i\xad", "í")
        )
        name = re.sub(r"\s*/+\s*", " // ", name)
        name = {
            "Dr. Leonard Bones McCoy": 'Dr. Leonard "Bones" McCoy',
            "Intrepid Advesary": "Intrepid Adversary",
        }.get(name, name)
        oid = ids.get(entry) or names.resolve(name)
        if not oid and len(aliases.get(entry, [])) == 1:
            oid = next(iter(aliases[entry]))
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


def reconcile(lists, ids, gaps):
    """Retain disputed appearances without treating aliases as extra slots."""

    def index(names):
        return {ids[n]: n for n in names}

    previous = {}
    for i, row in enumerate(lists):
        at = row["at"]
        board = index(row["board"])
        changes = row["changes"]
        adds = index(changes.get("in", []))
        cuts = index(changes.get("out", []))
        supplement = {k: n for k, n in adds.items() if k not in board}
        if "mirror" in row:
            check = index(row["mirror"])
            # A mirror alone cannot introduce a card. It can corroborate
            # retention of an earlier official slot omitted from a short list.
            for k in check.keys() & previous.keys() - board.keys() - cuts.keys():
                supplement.setdefault(k, previous[k])
            disputed = sorted(board[k] for k in board.keys() - check.keys())
            if disputed:
                gaps.append(f"{at} listed by Wizards only: {disputed}")
            if check.keys() - board.keys() - supplement.keys():
                raise ValueError(f"Unexplained Arena mirror difference at {at}")
        if supplement:
            row["supplement"] = sorted(supplement.values())
            gaps.append(
                f"{at} {len(row['board'])} listed slots, plus changelog or corroborated carryovers: {row['supplement']}"
            )
        board.update(supplement)
        if changes:
            absent = sorted(cuts[k] for k in cuts.keys() - previous.keys())
            if absent:
                # OUT establishes prior presence, even when the prior list disagrees.
                prior = lists[i - 1]
                prior["supplement"] = sorted(prior.get("supplement", []) + absent)
                gaps.append(
                    f"{at} outgoing only, included with prior edition: {absent}"
                )
            retained = sorted(cuts[k] for k in cuts.keys() & board.keys() - adds.keys())
            if retained:
                gaps.append(f"{at} listed despite OUT: {retained}")
            unlogged = sorted(
                board[k] for k in board.keys() - previous.keys() - adds.keys()
            )
            if unlogged:
                gaps.append(f"{at} list additions outside changelog: {unlogged}")
        previous = board


def fetch(archive, bulk, start, end):
    if start < VINTAGE[0][0] or end > "2026-12-14" or start > end:
        raise ValueError(
            "Update the dated official captures before extending the window"
        )
    snapshots = {}
    entries = set()
    for slug in CUBES:
        snapshot = normalize(*cube_history(CUBES[slug], start), start)
        for _, board in replay(snapshot, end):
            entries.update(board)
        snapshots[slug] = snapshot
        print(slug, len(snapshot["events"]), "events,", len(snapshot["gaps"]), "gaps")
    vintage_receipts, arena_receipts, vintage_gaps = [], [], []
    vintage = vintage_lists(vintage_receipts, vintage_gaps)
    powered = powered_lists(arena_receipts)
    mirror = normalize(*cube_history(MIRROR, start), start)
    for row, cutoff in zip(
        powered,
        [
            "2025-11-15",
            "2026-01-18",
            "2026-02-28",
            "2026-04-15",
            "2026-06-20",
            "2026-09-22",
            "2026-11-05",
            "2026-12-14",
        ],
        strict=True,
    ):
        board = next(replay(mirror, cutoff))[1]
        row["mirror_at"] = cutoff
        row["mirror"] = sorted(board.elements())
        entries.update(board)
    for row in vintage + powered:
        entries.update(row["board"])
        for names in row["changes"].values():
            entries.update(names)
    identities = list(resolve(entries, printings(bulk), end))
    ids = {r["entry"]: r["oracle_id"] or r["entry"] for r in identities}
    arena_gaps = [
        "March 31 update still labels the revised list 3.0. Editions follow event dates."
    ]
    reconcile(vintage, ids, vintage_gaps)
    reconcile(powered, ids, arena_gaps)
    vintage_gaps.append(
        "League lists and update articles cannot rule out unannounced edits between captures. June 30 and December 15 use 2025 preview dates."
    )
    snapshots["mtgo-vintage"] = official_history(
        "MTGO Vintage Cube", MTGO, vintage, vintage_receipts, vintage_gaps, start
    )
    arena = official_history(
        "Arena Powered Cube", ARENA, powered, arena_receipts, arena_gaps, start
    )
    arena["launch"] = (
        "https://magic.wizards.com/en/news/mtg-arena/announcing-the-arena-powered-cube"
    )
    arena["mirror"] = {
        k: mirror[k] for k in ("id", "short_id", "owner", "version", "receipts", "gaps")
    }
    snapshots["arena-powered"] = arena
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
        excluded_mtgo_variants={
            "No Holds Barred (510-card event)": {
                "2025-12": "https://www.mtgo.com/news/no-holds-barred-vintage-cube-2025",
                "2026-11": "https://www.mtgo.com/news/nhb-vc-26",
            }
        },
        excluded_lsv_variants=["PowerLSV", "LSVCubeInit", "LSVRetro"],
    )
    (archive / "snapshots").mkdir(parents=True, exist_ok=True)
    for slug, snapshot in snapshots.items():
        # One line per event or edition keeps the large histories diffable.
        header = {k: v for k, v in snapshot.items() if k not in ("editions", "events")}
        chunks = [json.dumps(header, ensure_ascii=False, indent=2)[:-2]]
        for field in ("editions", "events"):
            if field in snapshot:
                rows = ",\n".join(
                    json.dumps(
                        row, ensure_ascii=field == "events", separators=(",", ":")
                    )
                    for row in snapshot[field]
                )
                chunks.append(f'  "{field}": [\n{rows}\n  ]')
        (archive / "snapshots" / f"{slug}.json").write_text(
            ",\n".join(chunks) + "\n}\n"
        )
    (archive / "sources.json").write_text(
        json.dumps(sources, ensure_ascii=False, indent=2) + "\n"
    )
    (archive / "identities.jsonl").write_text(json_lines(identities))


def histories(snapshot, identities, start, end):
    """Group eligible slots by Oracle ID before measuring simultaneous copies."""

    def key(entry):
        row = identities[entry]
        return entry if "reason" in row else row["oracle_id"]

    boards = replay(snapshot, end)
    _, closing = next(boards)
    counts = Counter(key(entry) for entry in closing.elements())
    peak = counts.copy()
    at_close = set(counts)
    evidence = defaultdict(list)
    for entry, copies in closing.items():
        evidence[key(entry)].append(dict(at=end, closing=entry, copies=copies))

    for event, _ in boards:
        changes = defaultdict(lambda: dict(added=[], removed=[]))
        for side in ("added", "removed"):
            for entry in event[side]:
                changes[key(entry)][side].append(entry)
        for identity, change in changes.items():
            evidence[identity].append(dict(at=event["at"], id=event["id"], **change))
            counts[identity] += len(change["removed"]) - len(change["added"])
            peak[identity] = max(peak[identity], counts[identity])

    for identity, rows in evidence.items():
        rows.reverse()
        yield (
            identity,
            dict(
                present_at_open=bool(counts[identity]),
                present_at_close=identity in at_close,
                removed_only=identity not in at_close,
                max_copies=peak[identity],
                first_seen=start if counts[identity] else rows[0]["at"],
                last_seen=rows[-1]["at"],
                evidence=rows,
            ),
        )


def inventory(archive, sources, identities):
    facts = {}
    for entry, row in identities.items():
        if "reason" in row:
            facts[entry] = row
        else:
            facts[row["oracle_id"]] = {k: v for k, v in row.items() if k != "entry"}
    memberships = defaultdict(dict)
    for slug, source in sources["sources"].items():
        snapshot = json.loads((archive / "snapshots" / f"{slug}.json").read_text())
        if snapshot["id"] != source["id"]:
            raise ValueError(f"{slug}: wrong source")
        for identity, detail in histories(
            snapshot, identities, sources["window_start"], sources["window_end"]
        ):
            memberships[identity][slug] = detail

    ledger, excluded, unresolved = [], [], []
    for identity, details in sorted(memberships.items()):
        row = dict(
            facts[identity],
            sources=list(details),
            source_count=len(details),
            copies=max(d["max_copies"] for d in details.values()),
            source_details=details,
        )
        if row["oracle_id"] is None:
            unresolved.append(row)
        elif "reason" in row:
            excluded.append(row)
        else:
            ledger.append(row)
    return ledger, excluded, unresolved


def artifacts(archive, ledger, excluded, unresolved):
    target = io.StringIO()
    writer = csv.DictWriter(
        target,
        MEMBER_FIELDS,
        extrasaction="ignore",
        lineterminator="\n",
        dialect="excel-tab",
    )
    writer.writeheader()
    writer.writerows(
        sorted(ledger, key=lambda row: (row["name"].casefold(), row["oracle_id"]))
    )
    return {
        archive / "ledger.jsonl": json_lines(ledger),
        archive / "excluded.jsonl": json_lines(excluded),
        archive / "unresolved.jsonl": json_lines(unresolved),
        archive.parents[1] / "targets/cube-staples.tsv": target.getvalue(),
    }


def machinery(row):
    if row["layout"] != "normal":
        return row["layout"]
    types = row["type_line"].split(" — ")[0].split()
    return types[-1].lower() if types else "unknown"


def assignment(ledger, records, admitted):
    if __package__:
        from .coverage import first_owners
    else:
        from coverage import first_owners

    owners = first_owners(records.members.items(), admitted)
    totals = Counter()
    groups = defaultdict(list)
    for row in ledger:
        oid = row["oracle_id"]
        owner = owners[oid]
        totals[owner] += 1
        if owner == "cube-staples":
            cohort = (
                records.review[oid]["cohort"]
                if oid in records.review
                else f"derived/{machinery(row)}"
            )
            groups[row["source_count"], cohort].append(row["name"])
    ordered = sorted(groups, key=lambda key: (-key[0], -len(groups[key]), key[1]))
    return totals, {key: sorted(groups[key], key=str.casefold) for key in ordered}


def report(archive):
    if __package__:
        from .printing_records import read_printings
    else:
        from printing_records import read_printings

    ledger = [
        json.loads(line) for line in (archive / "ledger.jsonl").read_text().splitlines()
    ]
    records = read_records(archive.parents[1])
    totals, groups = assignment(
        ledger, records, (p.oracle_id for p in read_printings().values())
    )
    commit = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
    print(f"## Coverage as of `{commit}`\n")
    print(f"{totals['main']} admitted and {len(ledger) - totals['main']} missing.\n")
    print("| coverage_owner | Cards |\n| --- | ---: |")
    for slug in ("main", *records.members):
        if totals[slug]:
            print(f"| {slug} | {totals[slug]} |")
    print("\n### Implementation order for cube-staples\n")
    print(
        "More sources first, then larger groups. Derived groups use layout or card type.\n"
    )
    print("| Sources | Cohort | Count | Cards |\n| ---: | --- | ---: | --- |")
    for (count, cohort), names in groups.items():
        print(f"| {count} | {cohort} | {len(names)} | {', '.join(names)} |")


def check_bulk(bulk, sources, identities):
    with bulk.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    print(f"Bulk SHA-256 {digest} (pinned {sources['bulk']['sha256']})")
    for row in resolve(set(identities), printings(bulk), sources["window_end"]):
        previous = identities[row["entry"]]
        if row != previous:
            print("Drift", previous, "->", row)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    for command in ("fetch", "build", "verify", "report"):
        sub = commands.add_parser(command)
        sub.add_argument("--archive", type=Path, default=ARCHIVE)
        if command in ("fetch", "verify"):
            sub.add_argument("--bulk", type=Path, required=command == "fetch")
        if command == "fetch":
            sub.add_argument("--window-start", default="2025-06-14")
            sub.add_argument("--window-end", default="2026-12-14")
    args = parser.parse_args()
    archive = args.archive
    if args.command == "fetch":
        return fetch(archive, args.bulk, args.window_start, args.window_end)
    if args.command == "report":
        return report(archive)
    sources = json.loads((archive / "sources.json").read_text())
    identities = {
        row["entry"]: row
        for row in map(
            json.loads, (archive / "identities.jsonl").read_text().splitlines()
        )
    }
    rows = inventory(archive, sources, identities)
    for path, content in artifacts(archive, *rows).items():
        if args.command == "build":
            path.write_bytes(content.encode())
        elif not path.exists() or path.read_bytes() != content.encode():
            raise SystemExit(f"{path} differs from replay")
    if args.command == "verify" and args.bulk:
        check_bulk(args.bulk, sources, identities)
    action = "verified" if args.command == "verify" else "built"
    print(f"{action} {archive} ({sources['window_start']}..{sources['window_end']})")
    print(f"  ledger.jsonl: {len(rows[0])} eligible paper Oracle IDs")
    print(f"  excluded.jsonl: {len(rows[1])} excluded entries")
    print(f"  unresolved.jsonl: {len(rows[2])} unresolved entries")
    print(f"  targets/cube-staples.tsv: {len(rows[0])} rows")
    print("OK")


if __name__ == "__main__":
    main()
