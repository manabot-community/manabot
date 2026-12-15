"""Fetch public 17Lands game replays and frame them as Arena logs for Academy.

All network reads are paced and cached on disk. Card faces absent from the
bundled Arena table resolve via Scryfall's Arena-ID endpoint into a shared
disk cache, with token fallbacks synthesized from GRE fields.
"""

from __future__ import annotations

from dataclasses import dataclass
from datetime import datetime, timezone
from email.utils import parsedate_to_datetime
import gzip
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import ssl
import tempfile
from threading import Lock
import time
from typing import Any
from urllib.error import HTTPError, URLError
from urllib.parse import urlencode, urlparse
from urllib.request import Request, urlopen

import managym
from managym.arena_card_table import ArenaCard, ArenaCardCatalog, arena_cards

ORIGIN = "https://www.17lands.com"
SCRYFALL_ARENA_URL = "https://api.scryfall.com/cards/arena/{arena_id}"
MIN_17LANDS_INTERVAL = 0.5
MIN_SCRYFALL_INTERVAL = 0.08
RETRY_DELAYS = (1.0, 2.0)
RETRY_STATUS = {429, 500, 502, 503, 504}
DRAFT_ID_RE = re.compile(r"^[0-9a-f]{32}$", re.I)

EXAMPLE_GAMES: tuple[dict[str, str], ...] = (
    {
        "title": "TDM Premier Draft · Jeskai Control (17 turns)",
        "subtitle": "Alex Nikolic · Match 1, Game 1 · All cards supported",
        "expansion": "TDM",
        "url": "https://www.17lands.com/history/5fb59aff1fde453aa956a9727ed0a674/0/0",
    },
    {
        "title": "TDM Premier Draft · Jeskai Control (14 turns)",
        "subtitle": "Alex Nikolic · Match 2, Game 1 · All cards supported",
        "expansion": "TDM",
        "url": "https://www.17lands.com/history/5fb59aff1fde453aa956a9727ed0a674/1/0",
    },
    {
        "title": "TDM Premier Draft · Jeskai Control (23 turns)",
        "subtitle": "Alex Nikolic · Match 3, Game 1 · Long grindy game",
        "expansion": "TDM",
        "url": "https://www.17lands.com/history/5fb59aff1fde453aa956a9727ed0a674/2/0",
    },
)


@dataclass(frozen=True)
class GameRef:
    """Zero-based match and game indices matching 17Lands public URLs."""

    draft_id: str
    match_index: int
    game_index: int

    @property
    def url(self) -> str:
        return f"{ORIGIN}/history/{self.draft_id}/{self.match_index}/{self.game_index}"


@dataclass(frozen=True)
class ParsedLink:
    draft_id: str
    match_index: int | None = None
    game_index: int | None = None
    turn_hint: int | None = None

    @property
    def game_ref(self) -> GameRef | None:
        if self.match_index is None or self.game_index is None:
            return None
        return GameRef(self.draft_id, self.match_index, self.game_index)


@dataclass(frozen=True)
class EventGameChoice:
    ref: GameRef
    label: str
    match_index: int
    game_index: int
    won: bool
    on_play: bool
    total_turns: int | None


@dataclass(frozen=True)
class FetchedGame:
    ref: GameRef
    source_url: str
    arena_log: str
    cards: ArenaCardCatalog
    viewer_deck: tuple[str, ...]
    event_name: str
    expansion: str
    format: str
    player_name: str
    won: bool | None
    on_play: bool | None
    total_turns: int | None


def default_cache_dir() -> Path:
    override = os.environ.get("ACADEMY_17LANDS_CACHE_DIR")
    if override:
        return Path(override).expanduser().resolve()
    root = Path(os.environ.get("XDG_CACHE_HOME", str(Path.home() / ".cache")))
    return root / "managym" / "17lands"


def _ssl_context() -> ssl.SSLContext:
    try:
        import certifi

        ctx = ssl.create_default_context(cafile=certifi.where())
    except ImportError:
        ctx = ssl.create_default_context()
    ctx.minimum_version = ssl.TLSVersion.TLSv1_3
    return ctx


def _atomic_write(path: Path, body: bytes) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as handle:
        tmp = Path(handle.name)
        try:
            handle.write(body)
            handle.close()
            tmp.replace(path)
        finally:
            tmp.unlink(missing_ok=True)


def _retry_after(value: str | None) -> float:
    if not value:
        return 0.0
    if value.isdecimal():
        return float(value)
    try:
        when = parsedate_to_datetime(value)
    except ValueError:
        return 0.0
    if when.tzinfo is None:
        when = when.replace(tzinfo=timezone.utc)
    return max(0.0, (when - datetime.now(timezone.utc)).total_seconds())


def parse_17lands_url(raw: str) -> ParsedLink:
    """Parse a 17Lands game, draft, or deck URL (or bare draft_id[/match/game])."""
    text = raw.strip()
    if not text:
        raise ValueError("Paste a 17Lands game or draft link.")

    turn_hint: int | None = None
    turn_match = re.search(r"(?:[?&#]turn=|[?&#]t=)(\d+)", text)
    if turn_match:
        turn_hint = int(turn_match.group(1))

    if "://" in text or text.lower().startswith(("17lands.com/", "www.17lands.com/")):
        parsed = urlparse(text if "://" in text else f"https://{text}")
        host = (parsed.hostname or "").lower()
        if host not in {"17lands.com", "www.17lands.com"}:
            raise ValueError("Link must be a 17lands.com URL.")
        parts = [part for part in parsed.path.split("/") if part]
    else:
        parts = [part for part in text.split("?")[0].split("#")[0].split("/") if part]

    if not parts:
        raise ValueError("Unrecognized 17Lands URL.")

    if parts[0].lower() == "history" and len(parts) >= 4:
        draft_id = parts[1].lower()
        if not DRAFT_ID_RE.match(draft_id):
            raise ValueError("Invalid 17Lands draft ID in /history/ URL.")
        try:
            match_index = int(parts[2])
            game_index = int(parts[3])
        except ValueError as exc:
            raise ValueError("Match and game indices must be integers.") from exc
        if match_index < 0 or game_index < 0:
            raise ValueError("Match and game indices must be non-negative.")
        return ParsedLink(draft_id, match_index, game_index, turn_hint=turn_hint)

    if parts[0].lower() in {"details", "deck", "draft"} and len(parts) >= 2:
        draft_id = parts[1].lower()
        if not DRAFT_ID_RE.match(draft_id):
            raise ValueError("Invalid 17Lands draft ID in URL.")
        return ParsedLink(draft_id, turn_hint=turn_hint)

    if DRAFT_ID_RE.match(parts[0]):
        draft_id = parts[0].lower()
        if len(parts) >= 3:
            try:
                match_index = int(parts[1])
                game_index = int(parts[2])
            except ValueError as exc:
                raise ValueError("Match and game indices must be integers.") from exc
            if match_index < 0 or game_index < 0:
                raise ValueError("Match and game indices must be non-negative.")
            return ParsedLink(draft_id, match_index, game_index, turn_hint=turn_hint)
        return ParsedLink(draft_id, turn_hint=turn_hint)

    raise ValueError(
        "Expected a 17Lands link like https://www.17lands.com/history/<draft_id>/<match>/<game> "
        "or https://www.17lands.com/details/<draft_id>."
    )


class CachedJsonClient:
    """Sequential, paced, disk-cached JSON fetcher for 17Lands and Scryfall."""

    def __init__(self, cache_dir: Path | None = None) -> None:
        self.cache_dir = cache_dir or default_cache_dir()
        self._lock = Lock()
        self._next_17lands = 0.0
        self._next_scryfall = 0.0

    def get_17lands(
        self, path: str, params: dict[str, str | int] | None = None
    ) -> dict[str, Any]:
        url = ORIGIN + path
        if params:
            url += "?" + urlencode(params)
        cache_path = (
            self.cache_dir / "http" / f"{sha256(url.encode()).hexdigest()}.json"
        )
        if cache_path.is_file():
            return json.loads(cache_path.read_text(encoding="utf-8"))
        body = self._fetch_url(url, is_17lands=True)
        _atomic_write(cache_path, body)
        return json.loads(body.decode("utf-8"))

    def _fetch_url(self, url: str, *, is_17lands: bool) -> bytes:
        request = Request(
            url,
            headers={
                "Accept": "application/json",
                "Accept-Encoding": "gzip",
                "User-Agent": f"managym-academy/{managym.__version__}",
            },
        )
        ctx = _ssl_context()
        for delay in (*RETRY_DELAYS, None):
            with self._lock:
                now = time.monotonic()
                target = self._next_17lands if is_17lands else self._next_scryfall
                wait = max(0.0, target - now)
                if wait > 0:
                    time.sleep(wait)
                spacing = MIN_17LANDS_INTERVAL if is_17lands else MIN_SCRYFALL_INTERVAL
                if is_17lands:
                    self._next_17lands = time.monotonic() + spacing
                else:
                    self._next_scryfall = time.monotonic() + spacing
            try:
                with urlopen(request, timeout=25, context=ctx) as response:
                    body = response.read()
                if body.startswith(b"\x1f\x8b"):
                    body = gzip.decompress(body)
                return body
            except HTTPError as exc:
                if delay is None or exc.code not in RETRY_STATUS:
                    raise
                retry = _retry_after(exc.headers.get("Retry-After"))
                if retry > 30.0:
                    raise
                time.sleep(max(delay, retry))
            except (URLError, TimeoutError):
                if delay is None:
                    raise
                time.sleep(delay)
        raise RuntimeError(f"Failed to fetch {url}")

    def resolve_arena_cards(
        self,
        ids: set[int],
        *,
        token_fallbacks: dict[int, ArenaCard] | None = None,
    ) -> ArenaCardCatalog:
        """Resolve positive Arena grpIds via bundled table, disk cache, then Scryfall."""
        bundled = arena_cards()
        cache_path = self.cache_dir / "scryfall_arena_cards.json"
        cached: dict[str, dict[str, Any] | None] = {}
        if cache_path.is_file():
            try:
                cached = json.loads(cache_path.read_text(encoding="utf-8"))
            except json.JSONDecodeError:
                cached = {}

        imported: dict[int, ArenaCard] = {}
        dirty = False
        for arena_id in sorted(i for i in ids if i > 0):
            if arena_id in bundled:
                continue
            key = str(arena_id)
            if key in cached:
                entry = cached[key]
                if entry is not None:
                    imported[arena_id] = ArenaCard.model_validate(entry)
                continue
            # Query Scryfall for unmapped Arena grpId.
            try:
                raw = self._fetch_url(
                    SCRYFALL_ARENA_URL.format(arena_id=arena_id), is_17lands=False
                )
                card = _scryfall_to_arena_card(json.loads(raw.decode("utf-8")))
                imported[arena_id] = card
                cached[key] = card.model_dump(
                    mode="json", exclude_none=True, exclude_defaults=True
                )
            except HTTPError as exc:
                if exc.code == 404:
                    cached[key] = None
                else:
                    raise
            except (URLError, TimeoutError):
                continue
            dirty = True

        if dirty:
            _atomic_write(
                cache_path,
                json.dumps(cached, indent=2, sort_keys=True, ensure_ascii=False).encode(
                    "utf-8"
                ),
            )

        # Ensure tokens and unmapped secondary IDs never crash ArenaCardCatalog.
        for arena_id, fallback in (token_fallbacks or {}).items():
            if arena_id > 0 and arena_id not in bundled and arena_id not in imported:
                imported[arena_id] = fallback

        return ArenaCardCatalog(imported)


def _int_stat(value: Any) -> int | None:
    if isinstance(value, str) and re.fullmatch(r"-?\d+", value):
        return int(value)
    return value if type(value) is int else None


def _normalize_engine_name(full_name: str, front_name: str | None) -> str:
    """Prefer the front face name when managym registers a split/omen/DFC by it."""
    if not managym.unsupported_cards([full_name]):
        return full_name
    if front_name and not managym.unsupported_cards([front_name]):
        return front_name
    if " // " in full_name:
        head = full_name.split(" // ", 1)[0]
        if not managym.unsupported_cards([head]):
            return head
    return full_name


def _scryfall_to_arena_card(payload: dict[str, Any]) -> ArenaCard:
    faces = payload.get("card_faces") or []
    front = faces[0] if faces and isinstance(faces[0], dict) else {}
    full_name = str(payload.get("name") or front.get("name") or "Unknown")
    front_name = str(front["name"]) if isinstance(front.get("name"), str) else None
    name = _normalize_engine_name(full_name, front_name)
    mana_cost = payload.get("mana_cost") or front.get("mana_cost")
    colors = payload.get("colors")
    if colors is None:
        colors = front.get("colors")
    type_line = payload.get("type_line") or front.get("type_line")
    oracle_text = payload.get("oracle_text")
    if oracle_text is None and faces:
        oracle_text = "\n//\n".join(
            str(face.get("oracle_text") or "")
            for face in faces
            if isinstance(face, dict) and face.get("oracle_text")
        )
    keywords = [str(k) for k in payload.get("keywords") or []]
    power = _int_stat(
        payload.get("power") if "power" in payload else front.get("power")
    )
    toughness = _int_stat(
        payload.get("toughness") if "toughness" in payload else front.get("toughness")
    )
    return ArenaCard(
        name=name,
        cost=str(mana_cost) if mana_cost else None,
        colors=[str(c) for c in colors] if isinstance(colors, list) else None,
        type_line=str(type_line) if type_line else None,
        keywords=keywords or None,
        power=power,
        toughness=toughness,
        oracle_text=str(oracle_text or ""),
        scryfall_id=payload.get("id"),
    )


def _collect_ids_and_tokens(
    deck_build: dict[str, Any], events: list[dict[str, Any]]
) -> tuple[set[int], dict[int, ArenaCard]]:
    ids: set[int] = set()
    for group in deck_build.get("groups", ()):
        for card_id in group.get("cards", ()):
            if type(card_id) is int and card_id > 0:
                ids.add(card_id)

    token_fallbacks: dict[int, ArenaCard] = {}
    for message in events:
        state = message.get("gameStateMessage")
        if not isinstance(state, dict):
            continue
        for obj in state.get("gameObjects", ()):
            if not isinstance(obj, dict):
                continue
            obj_type = obj.get("type")
            if obj_type == "GameObjectType_Ability":
                keys = ("objectSourceGrpId",)
            elif obj_type == "GameObjectType_TriggerHolder":
                keys = ("grpId", "overlayGrpId")
            else:
                keys = ("grpId", "overlayGrpId", "objectSourceGrpId")
            for key in keys:
                value = obj.get(key)
                if type(value) is int and value > 0:
                    ids.add(value)
            if obj_type == "GameObjectType_Token":
                gid = obj.get("overlayGrpId") or obj.get("grpId")
                if type(gid) is int and gid > 0 and gid not in token_fallbacks:
                    subtypes = [
                        s.removeprefix("SubType_") for s in obj.get("subtypes", ())
                    ]
                    card_types = [
                        c.removeprefix("CardType_") for c in obj.get("cardTypes", ())
                    ]
                    label = " ".join(subtypes) if subtypes else " ".join(card_types)
                    type_line = " ".join(card_types)
                    if subtypes:
                        type_line = f"{type_line} — {' '.join(subtypes)}"
                    token_fallbacks[gid] = ArenaCard(
                        name=f"{label or 'Token'} Token"
                        if label and not label.endswith("Token")
                        else (label or "Token"),
                        type_line=type_line or "Token",
                    )
    return ids, token_fallbacks


def _frame_arena_log(
    history: dict[str, Any],
    deck_build: dict[str, Any],
    *,
    match_id: str,
    event_name: str,
    player_name: str,
    on_play: bool | None,
    won: bool | None,
    win_type: str | None,
    game_end_reason: str | None,
    game_number: int,
) -> str:
    viewer = int(history["seat_id"])
    opponent = int(history["opponent_seat_id"])
    events = history.get("events") or []
    if viewer == opponent or not events:
        raise ValueError("17Lands history returned no game events.")

    fallback_time = datetime.now(timezone.utc)
    lines: list[str] = []

    def timestamp(message: dict[str, Any]) -> datetime:
        saved = message.get("_timestamp")
        if isinstance(saved, str):
            try:
                return datetime.fromisoformat(saved.replace("Z", "+00:00"))
            except ValueError:
                pass
        return fallback_time

    def emit(blob: dict[str, Any], when: datetime, label: str = "") -> None:
        prefix = when.strftime("%m/%d/%Y %H:%M:%S")
        lines.append(
            f"[UnityCrossThreadLogger]{prefix} {label}"
            + json.dumps(blob, separators=(",", ":"))
        )

    def gre(message: dict[str, Any], when: datetime) -> None:
        emit({"greToClientEvent": {"greToClientMessages": [message]}}, when)

    first = timestamp(events[0])
    emit(
        {
            "matchGameRoomStateChangedEvent": {
                "gameRoomInfo": {
                    "gameRoomConfig": {
                        "matchId": match_id,
                        "eventId": event_name,
                        "reservedPlayers": [
                            {
                                "systemSeatId": viewer,
                                "playerName": player_name,
                                "userId": "viewer",
                            },
                            {
                                "systemSeatId": opponent,
                                "playerName": "Opponent",
                                "userId": "opponent",
                            },
                        ],
                    }
                }
            }
        },
        first,
    )
    groups = {
        group["name"]: list(group.get("cards", ()))
        for group in deck_build.get("groups", ())
        if isinstance(group, dict) and isinstance(group.get("name"), str)
    }
    gre(
        {
            "type": "GREMessageType_ConnectResp",
            "systemSeatIds": [viewer],
            "connectResp": {
                "deckMessage": {
                    "deckCards": groups.get("Maindeck", []),
                    "sideboardCards": groups.get("Sideboard", []),
                }
            },
        },
        first,
    )
    for message in events:
        when = timestamp(message)
        kind = message.get("type")
        if not isinstance(kind, str):
            continue
        if kind in {"GREMessageType_UIMessage", "ClientMessageType_UIMessage"}:
            ui = message.get("uiMessage")
            if isinstance(ui, dict) and "onChat" in ui:
                message = {**message, "uiMessage": {**ui, "onChat": {}}}
        if kind.startswith("ClientMessageType_"):
            name = (
                "ClientToGREUIMessage"
                if kind == "ClientMessageType_UIMessage"
                else "ClientToGREMessage"
            )
            emit(
                {
                    "clientToMatchServiceMessageType": (
                        f"ClientToMatchServiceMessageType_{name}"
                    ),
                    "payload": message,
                },
                when,
            )
        elif kind.startswith("GREMessageType_"):
            gre(message, when)

    last = timestamp(events[-1])
    if win_type and won is not None:
        winning_team = (
            (viewer if won else opponent) if win_type == "ResultType_WinLoss" else None
        )
        emit(
            {
                "StartingTeamId": viewer if on_play else opponent,
                "WinningTeamId": winning_team,
                "WinningType": win_type,
                "WinningReason": game_end_reason,
                "GameNumber": game_number,
            },
            last,
            "LogBusinessEvents ",
        )
        emit(
            {
                "matchGameRoomStateChangedEvent": {
                    "gameRoomInfo": {"finalMatchResult": {}}
                }
            },
            last,
        )
    return "\n".join(lines) + "\n"


def list_event_games(
    draft_id: str, *, client: CachedJsonClient | None = None
) -> tuple[str, str, list[EventGameChoice]]:
    """List replayable games inside a 17Lands draft/event."""
    client = client or CachedJsonClient()
    response = client.get_17lands("/data/event_details", {"draft_id": draft_id})
    details = response.get("details") or {}
    event_name = str(details.get("event_name") or "")
    expansion = str(details.get("expansion") or "")
    choices: list[EventGameChoice] = []
    for match_index, match in enumerate(details.get("match_results", ())):
        for game_index, result in enumerate(match.get("game_results", ())):
            if not result.get("history_s3_path"):
                continue
            won = bool(result.get("won"))
            on_play = bool(result.get("on_play"))
            turns = result.get("total_turns")
            outcome = "Win" if won else "Loss"
            seat = "On the play" if on_play else "On the draw"
            turn_note = f" · {turns} turns" if isinstance(turns, int) else ""
            ref = GameRef(draft_id, match_index, game_index)
            choices.append(
                EventGameChoice(
                    ref=ref,
                    label=(
                        f"Match {match_index + 1}, Game {game_index + 1} · "
                        f"{outcome} ({seat}{turn_note})"
                    ),
                    match_index=match_index,
                    game_index=game_index,
                    won=won,
                    on_play=on_play,
                    total_turns=turns if isinstance(turns, int) else None,
                )
            )
    return event_name, expansion, choices


def fetch_17lands_game(
    ref: GameRef, *, client: CachedJsonClient | None = None
) -> FetchedGame:
    """Fetch one public 17Lands game, resolve its card table, and frame its Arena log."""
    client = client or CachedJsonClient()
    info = client.get_17lands(
        "/data/history_info/",
        {
            "draft_id": ref.draft_id,
            "match_index": ref.match_index,
            "game_index": ref.game_index,
        },
    )
    history_path = info.get("history_path")
    deck_build = info.get("deck_build") or {}
    if not isinstance(history_path, str) or not history_path:
        raise ValueError("17Lands has no saved game replay for this match/game.")
    history = client.get_17lands("/data/history", {"history_path": history_path})

    # Optional event metadata for match result, expansion, and player name.
    event_name = ""
    expansion = ""
    fmt = ""
    match_id = f"17lands-{ref.draft_id}-{ref.match_index}"
    won: bool | None = None
    on_play: bool | None = None
    win_type: str | None = None
    game_end_reason: str | None = None
    total_turns: int | None = None
    game_number = ref.game_index + 1
    try:
        ev = client.get_17lands("/data/event_details", {"draft_id": ref.draft_id})
        details = ev.get("details") or {}
        event_name = str(details.get("event_name") or "")
        expansion = str(details.get("expansion") or "")
        fmt = str(details.get("format") or "")
        matches = details.get("match_results") or []
        if ref.match_index < len(matches):
            match = matches[ref.match_index]
            if isinstance(match.get("match_id"), str) and match["match_id"]:
                match_id = match["match_id"]
            games = match.get("game_results") or []
            if ref.game_index < len(games):
                res = games[ref.game_index]
                won = bool(res["won"]) if "won" in res else None
                on_play = bool(res["on_play"]) if "on_play" in res else None
                win_type = res.get("win_type")
                game_end_reason = res.get("game_end_reason")
                if isinstance(res.get("total_turns"), int):
                    total_turns = res["total_turns"]
                if isinstance(res.get("game_number"), int):
                    game_number = res["game_number"]
    except (HTTPError, URLError, TimeoutError, KeyError, TypeError):
        pass

    events = history.get("events") or []
    ids, token_fallbacks = _collect_ids_and_tokens(deck_build, events)
    cards = client.resolve_arena_cards(ids, token_fallbacks=token_fallbacks)

    # Resolve viewer's maindeck card names (using engine-normalized names).
    maindeck_ids: list[int] = []
    for group in deck_build.get("groups", ()):
        if isinstance(group, dict) and group.get("name") == "Maindeck":
            maindeck_ids = [
                c for c in group.get("cards", ()) if type(c) is int and c > 0
            ]
            break
    viewer_deck = tuple(
        cards.identify({"grpId": card_id}).name for card_id in maindeck_ids
    )

    player_name = "Player"
    log_text = _frame_arena_log(
        history,
        deck_build,
        match_id=match_id,
        event_name=event_name or f"17Lands {expansion}".strip(),
        player_name=player_name,
        on_play=on_play,
        won=won,
        win_type=win_type,
        game_end_reason=game_end_reason,
        game_number=game_number,
    )
    return FetchedGame(
        ref=ref,
        source_url=ref.url,
        arena_log=log_text,
        cards=cards,
        viewer_deck=viewer_deck,
        event_name=event_name,
        expansion=expansion,
        format=fmt,
        player_name=player_name,
        won=won,
        on_play=on_play,
        total_turns=total_turns,
    )
