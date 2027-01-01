"""Universal decklist normalization, live inspection, and safe URL import.

Turns real-world Magic decklists (Moxfield, MTGGoldfish, Archidekt, MTG Arena,
MTGO, 17Lands) into clean ``counted-lines-v1`` text while keeping native
``managym.admit_decklists`` as the single construction-admission authority.
"""

from __future__ import annotations

from collections import Counter
from collections.abc import Callable
from dataclasses import dataclass
from hashlib import sha256
import html
import json
import os
from pathlib import Path
import re
import ssl
import tempfile
import threading
import time
from typing import Any
from urllib.error import HTTPError, URLError
from urllib.parse import urlparse
from urllib.request import HTTPRedirectHandler, Request, build_opener

import managym
from managym.academy.seventeenlands import CachedJsonClient

_WUBRG = ("W", "U", "B", "R", "G")
_BASIC_LAND_COLORS = {
    "plains": "W",
    "island": "U",
    "swamp": "B",
    "mountain": "R",
    "forest": "G",
}
_CARD_NAME_FIXES = {
    "Bespoke B?": "Bespoke Bō",
    "All Good Things . . .": "All Good Things...",
    "Lorien Revealed": "Lórien Revealed",
}

_MAX_URL_BYTES = 512 * 1024
_URL_TIMEOUT_SECONDS = 8.0
_URL_CACHE_TTL_SECONDS = 6 * 3600
_ALLOWED_HOSTS = frozenset(
    {
        "mtggoldfish.com",
        "www.mtggoldfish.com",
        "archidekt.com",
        "www.archidekt.com",
        "17lands.com",
        "www.17lands.com",
        "moxfield.com",
        "www.moxfield.com",
    }
)

_COUNT_RE = re.compile(r"^(?:[xX]\s*)?(\d+)\s*[xX]?\s+(.+)$")
_ARCHIDEKT_TAIL_RE = re.compile(r"\s+\^[^^]*\^\s*$")
_BRACKET_TAG_RE = re.compile(r"\s+\[[^\]]+\]\s*$")
_FOIL_TAIL_RE = re.compile(r"(?:\s+\*(?:F|E|A|Foil|Etched)\*|\s+<[^>]+>)+\s*$", re.I)
_SET_COLLECTOR_RE = re.compile(
    r"\s+\([A-Za-z0-9]{2,6}\)(?:\s+[A-Za-z0-9★†-]+)?\s*$"
)
_SINGLE_SLASH_SPLIT_RE = re.compile(r"(?<!/)\s+/\s+(?!/)")

_MTGGOLDFISH_DECK_RE = re.compile(r"^/deck/(\d+)(?:/|$)")
_MTGGOLDFISH_ARCHETYPE_RE = re.compile(r"^/archetype/([^/?#]+)")
_MTGGOLDFISH_DOWNLOAD_HREF_RE = re.compile(r"/deck/download/(\d+)")
_ARCHIDEKT_DECK_RE = re.compile(r"^/decks/(\d+)(?:/|$)")
_MOXFIELD_DECK_RE = re.compile(r"^/decks/([A-Za-z0-9_-]+)(?:/|$)")
_17LANDS_RE = re.compile(
    r"^/(?:deck|history|pool|details|draft)/([A-Za-z0-9]{16,40})(?:/(\d+))?"
)
_HTML_TITLE_RE = re.compile(r"<title[^>]*>(.*?)</title>", re.I | re.S)


@dataclass(frozen=True)
class NormalizedDecklist:
    source: str
    name: str | None
    notes: tuple[str, ...]
    line_map: tuple[int, ...]


def _strip_card_decorations(raw_name: str) -> str:
    name = raw_name.strip()
    # Strip trailing inline comments like `# ramp` or `// note` (preserve split ` // `).
    if " #" in name:
        name = name.split(" #", 1)[0].strip()
    # Repeatedly strip Archidekt/Moxfield/Arena trailing metadata.
    for _ in range(4):
        prev = name
        name = _ARCHIDEKT_TAIL_RE.sub("", name).strip()
        name = _FOIL_TAIL_RE.sub("", name).strip()
        name = _BRACKET_TAG_RE.sub("", name).strip()
        name = _SET_COLLECTOR_RE.sub("", name).strip()
        name = _FOIL_TAIL_RE.sub("", name).strip()
        if name == prev:
            break
    # Normalize single-slash split cards (`Fire / Ice` -> `Fire // Ice`).
    if " / " in name and " // " not in name:
        name = _SINGLE_SLASH_SPLIT_RE.sub(" // ", name)
    return _CARD_NAME_FIXES.get(name, name)


def normalize_decklist_source(
    raw: str, *, blank_line_splits_sideboard: bool = False
) -> NormalizedDecklist:
    """Normalize Arena/Moxfield/MTGGoldfish/Archidekt/MTGO text to counted-lines-v1."""
    cleaned = raw.lstrip("\ufeff")
    lines = cleaned.splitlines()
    out_lines: list[str] = []
    line_map: list[int] = []
    notes: list[str] = []
    extracted_name: str | None = None

    section = "main"
    in_about = False
    skip_section = False
    saw_main_entry = False
    saw_explicit_section = False
    had_commander = False
    had_maybeboard = False
    normalized_names = False

    def emit(text: str, orig_line: int) -> None:
        out_lines.append(text)
        line_map.append(orig_line)

    for idx, raw_line in enumerate(lines, start=1):
        stripped = raw_line.strip()
        if not stripped:
            in_about = False
            if (
                blank_line_splits_sideboard
                and saw_main_entry
                and not saw_explicit_section
                and section == "main"
            ):
                section = "sideboard"
                emit("Sideboard", idx)
            continue
        if stripped.startswith("#") or stripped.startswith("//"):
            continue

        lower = stripped.rstrip(":").strip().lower()
        if lower == "about":
            in_about = True
            continue
        if in_about:
            if lower.startswith("name "):
                candidate = stripped[5:].strip()
                if candidate:
                    extracted_name = candidate[:120]
            continue

        if lower in ("deck", "main", "mainboard", "main deck", "maindeck"):
            saw_explicit_section = True
            skip_section = False
            if section != "main":
                section = "main"
                emit("Main", idx)
            continue
        if lower in ("sideboard", "side board", "companion"):
            saw_explicit_section = True
            skip_section = False
            if section != "sideboard":
                section = "sideboard"
                emit("Sideboard", idx)
            continue
        if lower in ("commander", "oathbreaker"):
            saw_explicit_section = True
            skip_section = False
            had_commander = True
            if section != "main":
                section = "main"
                emit("Main", idx)
            continue
        if lower in ("maybeboard", "considering", "tokens", "acquireboard"):
            saw_explicit_section = True
            skip_section = True
            had_maybeboard = True
            continue
        if skip_section:
            continue

        match = _COUNT_RE.match(stripped)
        if not match:
            # Pass unrecognized lines through so managym's line diagnostics report them.
            emit(stripped, idx)
            continue
        count_str, raw_card = match.groups()
        card_name = _strip_card_decorations(raw_card)
        if card_name != raw_card.strip():
            normalized_names = True
        if section == "main":
            saw_main_entry = True
        emit(f"{count_str} {card_name}", idx)

    if had_commander:
        notes.append(
            "Commander zone rules are not active yet; commander card was placed in the main deck."
        )
    if had_maybeboard:
        notes.append("Ignored Maybeboard / Considering section.")
    if normalized_names:
        notes.append("Normalized card names and printing tags.")

    normalized_text = ("\n".join(out_lines) + "\n") if out_lines else ""
    return NormalizedDecklist(
        source=normalized_text,
        name=extracted_name,
        notes=tuple(notes),
        line_map=tuple(line_map),
    )


_CARD_META_LOCK = threading.Lock()
_CARD_META: dict[str, dict[str, Any]] | None = None


def _card_metadata_index() -> dict[str, dict[str, Any]]:
    """Lowercase card names and front-face aliases share cached metadata."""
    global _CARD_META
    if _CARD_META is not None:
        return _CARD_META
    with _CARD_META_LOCK:
        if _CARD_META is not None:
            return _CARD_META
        raw_cards = json.loads(managym.card_definitions_json())
        index: dict[str, dict[str, Any]] = {}
        for item in raw_cards:
            if not isinstance(item, dict) or item.get("is_token"):
                continue
            name = str(item.get("name") or "").strip()
            if not name:
                continue
            types_obj = item.get("types") or {}
            card_types = (
                types_obj.get("types") if isinstance(types_obj, dict) else ()
            ) or ()
            is_land = "Land" in card_types
            is_creature = "Creature" in card_types
            mana_cost = item.get("mana_cost")
            mana_value = 0
            colors: list[str] = []
            if isinstance(mana_cost, dict):
                mana_value = int(mana_cost.get("mana_value") or 0)
                cost = mana_cost.get("cost") or ()
                if isinstance(cost, list) and len(cost) >= 5:
                    for i, sym in enumerate(_WUBRG):
                        if int(cost[i] or 0) > 0:
                            colors.append(sym)
            low = name.lower()
            if is_land and low in _BASIC_LAND_COLORS and not colors:
                colors = [_BASIC_LAND_COLORS[low]]
            meta = {
                "name": name,
                "mana_value": mana_value,
                "colors": tuple(colors),
                "is_land": is_land,
                "is_creature": is_creature,
            }
            index[low] = meta
            if " // " in low:
                front = low.split(" // ", 1)[0].strip()
                index.setdefault(front, meta)
        _CARD_META = index
        return index


def inspect_decklist_source(
    raw: str,
    *,
    name: str | None = None,
    filename: str = "deck.txt",
    blank_line_splits_sideboard: bool = False,
) -> dict[str, Any]:
    """Normalize, validate, and summarize a single decklist with coverage and curve."""
    normalized = normalize_decklist_source(
        raw, blank_line_splits_sideboard=blank_line_splits_sideboard
    )
    resolved_name = (name or "").strip() or normalized.name or None
    source = normalized.source

    if not source.strip():
        return {
            "admitted": False,
            "normalized_source": "",
            "name": resolved_name,
            "main_count": 0,
            "sideboard_count": 0,
            "supported_copies": 0,
            "total_copies": 0,
            "unsupported_cards": [],
            "colors": [],
            "mana_curve": [
                {"cmc": label, "count": 0}
                for label in ("0", "1", "2", "3", "4", "5", "6+")
            ],
            "groups": {"creatures": [], "spells": [], "lands": [], "sideboard": []},
            "issues": [
                {
                    "line": None,
                    "section": "main",
                    "card_name": None,
                    "code": "empty",
                    "message": "Paste a decklist or load a URL first.",
                }
            ],
            "notes": list(normalized.notes),
        }

    # Parse entries locally from normalized text so we can show coverage even when admission fails.
    meta_index = _card_metadata_index()
    section = "main"
    main_count = 0
    sideboard_count = 0
    supported_copies = 0
    total_copies = 0
    unsupported_seen: dict[str, None] = {}
    color_set: set[str] = set()
    curve: Counter[str] = Counter()
    group_creatures: dict[str, dict[str, Any]] = {}
    group_spells: dict[str, dict[str, Any]] = {}
    group_lands: dict[str, dict[str, Any]] = {}
    group_sideboard: dict[str, dict[str, Any]] = {}

    def add_group(bucket: dict[str, dict[str, Any]], card_name: str, qty: int, supported: bool) -> None:
        key = card_name.lower()
        existing = bucket.get(key)
        if existing is None:
            bucket[key] = {"count": qty, "name": card_name, "supported": supported}
        else:
            existing["count"] += qty

    for line in source.splitlines():
        low = line.strip().lower()
        if low in ("main", "deck"):
            section = "main"
            continue
        if low == "sideboard":
            section = "sideboard"
            continue
        m = _COUNT_RE.match(line.strip())
        if not m:
            continue
        count = int(m.group(1))
        card = m.group(2).strip()
        if count <= 0:
            continue
        total_copies += count
        if section == "main":
            main_count += count
        else:
            sideboard_count += count
        meta = meta_index.get(card.lower())
        if meta is not None:
            supported_copies += count
            color_set.update(meta["colors"])
            display = str(meta["name"])
            if section == "sideboard":
                add_group(group_sideboard, display, count, True)
            elif meta["is_land"]:
                add_group(group_lands, display, count, True)
            else:
                mv = int(meta["mana_value"])
                bucket = "6+" if mv >= 6 else str(max(0, mv))
                curve[bucket] += count
                if meta["is_creature"]:
                    add_group(group_creatures, display, count, True)
                else:
                    add_group(group_spells, display, count, True)
        else:
            unsupported_seen.setdefault(card, None)
            target = group_sideboard if section == "sideboard" else group_spells
            add_group(target, card, count, False)

    admitted = False
    issues: list[dict[str, Any]] = []
    try:
        managym.admit_decklists([("deck", managym.Decklist(source, filename))])
        admitted = True
    except managym.DeckImportError as exc:
        doc = exc.decklists.get("deck")
        if doc is not None:
            for issue in doc.issues:
                orig_line = (
                    normalized.line_map[issue.line - 1]
                    if issue.line and 1 <= issue.line <= len(normalized.line_map)
                    else issue.line
                )
                issues.append(
                    {
                        "line": orig_line,
                        "section": issue.section.as_str()
                        if hasattr(issue.section, "as_str")
                        else (str(issue.section) if issue.section else None),
                        "card_name": issue.card_name,
                        "code": issue.code,
                        "message": issue.message,
                    }
                )
                if issue.code in ("unknown", "unsupported") and issue.card_name:
                    unsupported_seen.setdefault(issue.card_name, None)

    return {
        "admitted": admitted,
        "normalized_source": source,
        "name": resolved_name,
        "main_count": main_count,
        "sideboard_count": sideboard_count,
        "supported_copies": supported_copies,
        "total_copies": total_copies,
        "unsupported_cards": list(unsupported_seen.keys()),
        "colors": [c for c in _WUBRG if c in color_set],
        "mana_curve": [
            {"cmc": label, "count": curve.get(label, 0)}
            for label in ("0", "1", "2", "3", "4", "5", "6+")
        ],
        "groups": {
            "creatures": list(group_creatures.values()),
            "spells": list(group_spells.values()),
            "lands": list(group_lands.values()),
            "sideboard": list(group_sideboard.values()),
        },
        "issues": issues,
        "notes": list(normalized.notes),
    }


def _ssl_context() -> ssl.SSLContext:
    try:
        import certifi

        ctx = ssl.create_default_context(cafile=certifi.where())
    except ImportError:
        ctx = ssl.create_default_context()
    ctx.minimum_version = ssl.TLSVersion.TLSv1_2
    return ctx


class _AllowlistedRedirectHandler(HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        parsed = urlparse(newurl)
        host = (parsed.hostname or "").lower()
        if parsed.scheme != "https" or host not in _ALLOWED_HOSTS:
            raise ValueError("Redirected outside supported deck sites.")
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def _url_cache_dir() -> Path:
    base = os.environ.get("MANABOT_CACHE_DIR")
    root = Path(base).expanduser() if base else Path.home() / ".cache" / "manabot"
    return root / "deck-url-imports"


def _fetch_allowed_url(
    url: str,
    *,
    accept: str = "text/plain, text/html, application/json",
    user_agent: str = "manabot-academy/1.0 (+https://play.manabot.gg)",
    delay_seconds: float = 0,
) -> str:
    parsed = urlparse(url)
    host = (parsed.hostname or "").lower()
    if parsed.scheme != "https" or host not in _ALLOWED_HOSTS:
        raise ValueError("Only HTTPS links from supported deck sites are allowed.")

    cache_path = _url_cache_dir() / f"{sha256(url.encode('utf-8')).hexdigest()}.txt"
    try:
        if cache_path.is_file():
            age = time.time() - cache_path.stat().st_mtime
            if age < _URL_CACHE_TTL_SECONDS:
                return cache_path.read_text(encoding="utf-8")
    except OSError:
        pass

    if delay_seconds:
        time.sleep(delay_seconds)
    req = Request(
        url,
        headers={
            "User-Agent": user_agent,
            "Accept": accept,
        },
    )
    import urllib.request

    https_handler = urllib.request.HTTPSHandler(context=_ssl_context())
    opener = build_opener(_AllowlistedRedirectHandler(), https_handler)
    with opener.open(req, timeout=_URL_TIMEOUT_SECONDS) as resp:
        data = resp.read(_MAX_URL_BYTES + 1)
    if len(data) > _MAX_URL_BYTES:
        raise ValueError("Remote deck response exceeded the 512 KiB size limit.")
    text = data.decode("utf-8", errors="replace")

    try:
        cache_path.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.NamedTemporaryFile(
            mode="w", encoding="utf-8", dir=cache_path.parent, delete=False
        ) as tmp:
            tmp.write(text)
            tmp_path = Path(tmp.name)
        tmp_path.replace(cache_path)
    except OSError:
        pass
    return text


def _extract_html_title(markup: str, suffix: str) -> str | None:
    match = _HTML_TITLE_RE.search(markup)
    if not match:
        return None
    title = html.unescape(re.sub(r"\s+", " ", match.group(1))).strip()
    if suffix and title.lower().endswith(suffix.lower()):
        title = title[: -len(suffix)].strip(" -|·")
    return title[:120] or None


def _mtggoldfish_archetype(slug: str, fetch: Callable[..., str]) -> tuple[str, str]:
    page = fetch(f"https://www.mtggoldfish.com/archetype/{slug}", accept="text/html")
    match = _MTGGOLDFISH_DOWNLOAD_HREF_RE.search(page)
    if not match:
        raise ValueError(f"Could not find a downloadable decklist for {slug}.")
    return match.group(1), page


def _download_mtggoldfish(
    deck_id: str, title: str | None, fetch: Callable[..., str]
) -> dict[str, Any]:
    raw = fetch(f"https://www.mtggoldfish.com/deck/download/{deck_id}", accept="text/plain")
    return inspect_decklist_source(
        raw,
        name=title or f"MTGGoldfish #{deck_id}",
        filename=f"mtggoldfish-{deck_id}.txt",
        blank_line_splits_sideboard=True,
    )


def _import_mtggoldfish(path: str, original_url: str) -> dict[str, Any]:
    title: str | None = None
    deck_match = _MTGGOLDFISH_DECK_RE.match(path)
    if deck_match:
        deck_id = deck_match.group(1)
        try:
            page_html = _fetch_allowed_url(
                f"https://www.mtggoldfish.com/deck/{deck_id}", accept="text/html"
            )
            title = _extract_html_title(page_html, "Deck")
        except (OSError, URLError, ValueError):
            title = None
    else:
        arch_match = _MTGGOLDFISH_ARCHETYPE_RE.match(path)
        if not arch_match:
            raise ValueError(
                "Expected an MTGGoldfish /deck/<id> or /archetype/<slug> link."
            )
        deck_id, page_html = _mtggoldfish_archetype(
            arch_match.group(1), _fetch_allowed_url
        )
        title = _extract_html_title(page_html, "Deck")

    inspection = _download_mtggoldfish(deck_id, title, _fetch_allowed_url)
    return {
        "status": "ok",
        "provider": "mtggoldfish",
        "source_url": original_url,
        "name": inspection["name"],
        "source": inspection["normalized_source"],
        "inspection": inspection,
    }


def _import_archidekt(path: str, original_url: str) -> dict[str, Any]:
    match = _ARCHIDEKT_DECK_RE.match(path)
    if not match:
        raise ValueError("Expected an Archidekt /decks/<id> link.")
    deck_id = match.group(1)
    raw_json = _fetch_allowed_url(
        f"https://archidekt.com/api/decks/{deck_id}/", accept="application/json"
    )
    payload = json.loads(raw_json)
    title = str(payload.get("name") or f"Archidekt #{deck_id}").strip()[:120]
    main_lines: list[str] = []
    side_lines: list[str] = []
    for entry in payload.get("cards") or ():
        if not isinstance(entry, dict):
            continue
        qty = int(entry.get("quantity") or 0)
        if qty <= 0:
            continue
        categories = {
            str(cat).strip().lower() for cat in (entry.get("categories") or ())
        }
        if "maybeboard" in categories:
            continue
        card_obj = entry.get("card") or {}
        oracle = card_obj.get("oracleCard") if isinstance(card_obj, dict) else {}
        card_name = str(
            (oracle.get("name") if isinstance(oracle, dict) else None)
            or (card_obj.get("name") if isinstance(card_obj, dict) else "")
            or ""
        ).strip()
        if not card_name:
            continue
        line = f"{qty} {card_name}"
        if "sideboard" in categories:
            side_lines.append(line)
        else:
            main_lines.append(line)
    parts = [*main_lines]
    if side_lines:
        parts.append("Sideboard")
        parts.extend(side_lines)
    raw_text = "\n".join(parts) + "\n"
    inspection = inspect_decklist_source(
        raw_text, name=title, filename=f"archidekt-{deck_id}.txt"
    )
    return {
        "status": "ok",
        "provider": "archidekt",
        "source_url": original_url,
        "name": inspection["name"] or title,
        "source": inspection["normalized_source"],
        "inspection": inspection,
    }


def _import_17lands(path: str, original_url: str) -> dict[str, Any]:
    match = _17LANDS_RE.match(path)
    if not match:
        raise ValueError("Expected a 17Lands /deck/<id> or /history/<id> link.")
    draft_id = match.group(1)
    deck_index = int(match.group(2)) if match.group(2) is not None else 0
    client = CachedJsonClient()
    payload = client.get_17lands(
        "/data/deck", {"draft_id": draft_id, "deck_index": deck_index}
    )
    cards_map = payload.get("cards") or {}
    groups = payload.get("groups") or ()
    main_counts: Counter[str] = Counter()
    side_counts: Counter[str] = Counter()
    for group in groups:
        if not isinstance(group, dict):
            continue
        gname = str(group.get("name") or "").strip().lower()
        target = side_counts if "side" in gname else main_counts
        for card_id in group.get("cards") or ():
            info = cards_map.get(str(card_id)) or cards_map.get(card_id) or {}
            cname = str(info.get("name") or "").strip()
            if cname:
                target[cname] += 1
    lines = [f"{qty} {name}" for name, qty in sorted(main_counts.items())]
    if side_counts:
        lines.append("Sideboard")
        lines.extend(f"{qty} {name}" for name, qty in sorted(side_counts.items()))
    event = payload.get("event_info") or {}
    expansion = str(event.get("expansion") or "").upper()
    colors = str(payload.get("main_colors") or "").upper()
    title_parts = ["17Lands", expansion or None, colors or None]
    title = " · ".join(p for p in title_parts if p)
    raw_text = "\n".join(lines) + "\n"
    inspection = inspect_decklist_source(
        raw_text, name=title, filename=f"17lands-{draft_id[:8]}.txt"
    )
    return {
        "status": "ok",
        "provider": "17lands",
        "source_url": original_url,
        "name": inspection["name"] or title,
        "source": inspection["normalized_source"],
        "inspection": inspection,
    }


def import_deck_from_url(url: str) -> dict[str, Any]:
    """Fetch and inspect a decklist from MTGGoldfish, Archidekt, or 17Lands.

    Moxfield links return a structured ``manual_paste_required`` response so the
    UI gives an instant copy-paste prompt instead of hitting Cloudflare blocks.
    """
    cleaned = url.strip()
    if not cleaned:
        raise ValueError("Enter a deck URL from MTGGoldfish, Archidekt, 17Lands, or Moxfield.")
    if not cleaned.startswith(("http://", "https://")):
        cleaned = f"https://{cleaned}"
    parsed = urlparse(cleaned)
    host = (parsed.hostname or "").lower()
    if host in ("moxfield.com", "www.moxfield.com"):
        if not _MOXFIELD_DECK_RE.match(parsed.path):
            raise ValueError("Expected a Moxfield /decks/<id> link.")
        return {
            "status": "manual_paste_required",
            "provider": "moxfield",
            "source_url": cleaned,
            "message": (
                "Moxfield blocks automated URL fetching. On Moxfield, click "
                "Export → Copy for MTG Arena (or Download .txt) and paste the list below."
            ),
        }
    if host in ("mtggoldfish.com", "www.mtggoldfish.com"):
        try:
            return _import_mtggoldfish(parsed.path, cleaned)
        except HTTPError as exc:
            raise ValueError(f"MTGGoldfish returned HTTP {exc.code}.") from exc
        except URLError as exc:
            raise ValueError("Could not reach MTGGoldfish.") from exc
    if host in ("archidekt.com", "www.archidekt.com"):
        try:
            return _import_archidekt(parsed.path, cleaned)
        except HTTPError as exc:
            raise ValueError(f"Archidekt returned HTTP {exc.code}.") from exc
        except URLError as exc:
            raise ValueError("Could not reach Archidekt.") from exc
    if host in ("17lands.com", "www.17lands.com"):
        try:
            return _import_17lands(parsed.path, cleaned)
        except (HTTPError, URLError, RuntimeError) as exc:
            raise ValueError(f"Could not fetch deck from 17Lands: {exc}") from exc
    raise ValueError(
        "Supported URLs: MTGGoldfish, Archidekt, 17Lands (or paste plain text / Arena export from Moxfield)."
    )


def search_supported_cards(query: str, *, limit: int = 24) -> list[dict[str, Any]]:
    """Match full names once, reserving the first slots for prefixes."""
    needle = query.strip().lower()
    if not needle or limit <= 0:
        return []

    prefixes = []
    substrings = []
    for name, card in _card_metadata_index().items():
        if needle not in name or name != card["name"].lower():
            continue
        if name.startswith(needle):
            prefixes.append(card)
            if len(prefixes) == limit:
                break
        elif len(substrings) < limit:
            substrings.append(card)
    return [card.copy() for card in (prefixes + substrings)[:limit]]


_COVERAGE_CACHE: dict[str, Any] | None = None


def supported_coverage_summary() -> dict[str, Any]:
    """Return total supported card count and major implemented sets."""
    global _COVERAGE_CACHE
    if _COVERAGE_CACHE is not None:
        return _COVERAGE_CACHE
    known_sets = (
        ("TLA", "Avatar: The Last Airbender", True),
        ("FRA", "Reality Fracture", True),
        ("HOB", "The Hobbit", True),
        ("MSH", "Marvel Super Heroes", True),
        ("SOS", "Secrets of Strixhaven", True),
        ("TMT", "Teenage Mutant Ninja Turtles", True),
        ("ECL", "Lorwyn Eclipsed", True),
        ("SPM", "Marvel's Spider-Man", True),
        ("EOE", "Edge of Eternities", True),
        ("FIN", "Final Fantasy", True),
        ("TDM", "Tarkir: Dragonstorm", True),
        ("DFT", "Aetherdrift", True),
        ("FDN", "Foundations", True),
        ("DSK", "Duskmourn: House of Horror", False),
        ("BLB", "Bloomburrow", False),
        ("OTJ", "Outlaws of Thunder Junction", False),
        ("MKM", "Murders at Karlov Manor", False),
        ("LCI", "The Lost Caverns of Ixalan", False),
        ("WOE", "Wilds of Eldraine", False),
        ("VOW", "Innistrad: Crimson Vow", True),
    )
    sets_summary: list[dict[str, Any]] = []
    for code, name, has_trophies in known_sets:
        count = len(managym.set_cards([code.lower()]))
        if count > 0:
            sets_summary.append(
                {"code": code, "name": name, "cards": count, "has_trophies": has_trophies}
            )
    _COVERAGE_CACHE = {
        "total_cards": int(managym.CARD_DEFINITION_COUNT),
        "sets": sets_summary,
    }
    return _COVERAGE_CACHE
