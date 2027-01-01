"""Server-scoped deck pools and named native deck serialization.

Pools let any caller (training loops, scripts, or external trainers) register
collections of ``managym.Deck`` objects that Academy can sample fresh matchups
from without importing any training framework or corpus format.
"""

from __future__ import annotations

from collections import Counter
from collections.abc import Sequence
from dataclasses import dataclass, replace
import hashlib
import json
import logging
import os
from pathlib import Path
import random
import re
import tempfile
from typing import Any
from urllib.error import URLError
from urllib.parse import parse_qs, urlsplit
from urllib.request import Request, urlopen

import managym
from managym.academy.deck_sources import _card_metadata_index
from managym.disclosure import DecklistDisclosure

POOL_ID_PATTERN = re.compile(r"^[A-Za-z0-9_.-]+$")
POOL_PREFIX = "pool:"
DEFAULT_HOSTED_INDEX_URL = "https://policies.manabot.gg/index.json"
_POOLS_V2_SHA256 = "fcf307a506405682936f8310f6eb1059cba23c2ee2ff947e6b137af449004ecb"
_BASIC_COLORS = (
    ("Plains", "W"),
    ("Island", "U"),
    ("Swamp", "B"),
    ("Mountain", "R"),
    ("Forest", "G"),
)
_WUBRG_ORDER = "WUBRG"
_LOGGER = logging.getLogger(__name__)


def canonical_colors(raw: str | None) -> str | None:
    """Normalize a color filter like ``ru`` or ``U/R`` to canonical WUBRG order."""
    if not raw:
        return None
    cleaned = raw.strip()
    if not cleaned:
        return None
    if cleaned.casefold() in ("any", "all"):
        return None
    if cleaned.casefold() in ("c", "colorless"):
        return "Colorless"
    letters = {ch for ch in cleaned.upper() if ch in _WUBRG_ORDER}
    if not letters:
        raise ValueError(f"Unsupported color filter: {raw!r}.")
    return "".join(ch for ch in _WUBRG_ORDER if ch in letters)


def _trophy_colors(deck: managym.Deck) -> str:
    letters = "".join(
        code for land, code in _BASIC_COLORS if deck.main.get(land, 0) > 0
    )
    return letters or "Colorless"


@dataclass(frozen=True)
class NamedDeck:
    """One native deck paired with a display label for Academy."""

    name: str
    deck: managym.Deck
    colors: str = ""

    def __post_init__(self) -> None:
        cleaned = self.name.strip()
        if not cleaned or len(cleaned) > 120:
            raise ValueError("Deck name must be 1 to 120 non-whitespace characters.")
        if not isinstance(self.deck, managym.Deck):
            raise ValueError("NamedDeck.deck must be a managym.Deck.")
        if not self.colors:
            object.__setattr__(self, "colors", _trophy_colors(self.deck))


@dataclass(frozen=True)
class DeckPool:
    """Named population of decks Academy can sample fresh matchups from."""

    id: str
    label: str
    decks: tuple[NamedDeck, ...]
    default_decklists: DecklistDisclosure = "open"
    set_code: str | None = None
    set_name: str | None = None
    format: str | None = None
    source: str | None = None
    policy_fit: str | None = None
    released_at: str | None = None
    sealed: tuple[dict[str, int], ...] = ()

    def __post_init__(self) -> None:
        if not POOL_ID_PATTERN.match(self.id):
            raise ValueError(
                "Deck pool id must contain only ASCII letters, digits, '.', '_' or '-'."
            )
        if not self.label.strip():
            raise ValueError("Deck pool label must be non-empty.")
        if not self.decks:
            raise ValueError(f"Deck pool {self.id!r} must contain at least one deck.")

    @property
    def key(self) -> str:
        return f"{POOL_PREFIX}{self.id}"

    def color_counts(self) -> dict[str, int]:
        counts = Counter(deck.colors for deck in self.decks if deck.colors)
        return dict(
            sorted(counts.items(), key=lambda item: (-item[1], len(item[0]), item[0]))
        )

    def matching(self, colors: str | None = None) -> tuple[NamedDeck, ...]:
        wanted = canonical_colors(colors)
        if wanted is None:
            return self.decks
        filtered = tuple(deck for deck in self.decks if deck.colors == wanted)
        if not filtered:
            raise ValueError(
                f"Deck pool {self.label!r} has no {wanted} decks available."
            )
        return filtered

    def sample(self, rng: random.Random, *, colors: str | None = None) -> NamedDeck:
        candidates = self.matching(colors)
        return candidates[rng.randrange(len(candidates))]

    def sample_pair(
        self, rng: random.Random, *, colors: str | None = None
    ) -> tuple[NamedDeck, NamedDeck]:
        """Draw two distinct entries when the pool holds at least two decks."""
        candidates = self.matching(colors)
        if len(candidates) == 1:
            return candidates[0], candidates[0]
        first, second = rng.sample(range(len(candidates)), 2)
        return candidates[first], candidates[second]


def deck_to_source(deck: managym.Deck) -> str:
    """Format a native deck into Arena-style text for native DeckImport admission."""
    lines = [f"{count} {name}" for name, count in sorted(deck.main.items())]
    if deck.sideboard:
        lines.append("Sideboard")
        lines.extend(
            f"{count} {name}" for name, count in sorted(deck.sideboard.items())
        )
    return "\n".join(lines) + "\n"


def _pool_cards(counts: dict[str, int]) -> list[dict[str, Any]]:
    metadata = _card_metadata_index()
    return [
        {**metadata[name.lower()], "name": name, "count": count}
        for name, count in sorted(counts.items())
    ]


def sample_sealed_payload(pool: DeckPool) -> dict[str, Any]:
    """Deal one full inventory. Ordinary basics come from the builder's supply."""
    inventory = random.SystemRandom().choice(pool.sealed)
    cards = inventory.copy()
    for land, _ in _BASIC_COLORS:
        cards.pop(land, None)
    unsupported = managym.unsupported_cards(list(cards))
    dropped = sum(cards.pop(name) for name in unsupported)
    return {
        "name": f"{pool.set_code} Sealed",
        "main": [],
        "sideboard": _pool_cards(cards),
        "dropped_copies": dropped,
    }


def sample_deck_payload(pool: DeckPool, colors: str | None) -> dict[str, Any]:
    """Deal a build and its remaining pool, preserving the exact import names."""
    named = pool.sample(random.SystemRandom(), colors=colors)
    return {
        "pool_key": pool.key,
        "set_code": pool.set_code,
        "name": named.name,
        "colors": named.colors,
        "main": _pool_cards(named.deck.main),
        "sideboard": _pool_cards(named.deck.sideboard),
        "source": deck_to_source(named.deck),
    }


def deck_file_payload(
    deck: managym.Deck, *, name: str | None = None, filename: str | None = None
) -> dict[str, str]:
    """Build a DeckFileInput dictionary from a native managym.Deck."""
    payload: dict[str, str] = {
        "source": deck_to_source(deck),
        "filename": filename or f"{deck.identity[:10]}.txt",
    }
    if name is not None:
        payload["name"] = name
    return payload


_pools: dict[str, DeckPool] = {}


def set_deck_pools(pools: Sequence[DeckPool] | None) -> None:
    """Replace the server-scoped deck pool registry."""
    _pools.clear()
    if not pools:
        return
    for pool in pools:
        if pool.id in _pools:
            raise ValueError(f"Deck pool {pool.id!r} is already registered.")
        _pools[pool.id] = pool


def deck_pools() -> dict[str, DeckPool]:
    return dict(_pools)


def is_pool_key(value: object) -> bool:
    return isinstance(value, str) and value.startswith(POOL_PREFIX)


def parse_pool_key(key: str) -> tuple[str, str | None]:
    """Parse ``pool:<id>`` or ``pool:<id>?colors=<WUBRG>``."""
    raw = key.removeprefix(POOL_PREFIX) if key.startswith(POOL_PREFIX) else key
    parts = urlsplit(raw)
    pool_id = parts.path
    colors_raw = parse_qs(parts.query).get("colors", [None])[0]
    return pool_id, canonical_colors(colors_raw)


def resolve_deck_pool(key: str) -> DeckPool | None:
    pool_id, _ = parse_pool_key(key)
    pool = _pools.get(pool_id)
    if pool is None and pool_id == "tla":
        pool = _pools.get("held-out")
    return pool


def deck_pool_catalog() -> list[dict[str, Any]]:
    return [
        {
            "id": pool.id,
            "key": pool.key,
            "label": pool.label,
            "count": len(pool.decks),
            "default_decklists": pool.default_decklists,
            "set_code": pool.set_code,
            "set_name": pool.set_name,
            "format": pool.format,
            "source": pool.source,
            "policy_fit": pool.policy_fit,
            "released_at": pool.released_at,
            "colors": pool.color_counts(),
            **({"sealed_count": len(pool.sealed)} if pool.sealed else {}),
        }
        for pool in _pools.values()
    ]


def _ssl_context() -> Any:
    import ssl

    try:
        import certifi

        ctx = ssl.create_default_context(cafile=certifi.where())
    except ImportError:
        ctx = ssl.create_default_context()
    ctx.minimum_version = ssl.TLSVersion.TLSv1_3
    return ctx


def _cache_dir() -> Path:
    base = os.environ.get("MANABOT_CACHE_DIR")
    return Path(base).expanduser() if base else Path.home() / ".cache" / "manabot"


def _hosted_pools_enabled() -> bool:
    flag = os.environ.get("ACADEMY_HOSTED_POOLS")
    if flag is not None:
        return flag.strip().lower() not in ("0", "false", "no", "off")
    if os.environ.get("PYTEST_CURRENT_TEST"):
        return False
    return True


def _named_decks_from_entries(
    entries: Sequence[Any],
    *,
    expansion: str,
    allowed_splits: set[str],
) -> dict[str, list[NamedDeck]]:
    by_split: dict[str, list[NamedDeck]] = {split: [] for split in allowed_splits}
    for entry in entries:
        if not isinstance(entry, dict):
            continue
        split = entry.get("split")
        if split not in by_split:
            continue
        cards = entry.get("cards") or {}
        human_build = entry.get("human_build") or {}
        if not isinstance(cards, dict) or not isinstance(human_build, dict):
            continue
        if managym.unsupported_cards([*cards, *human_build]):
            continue
        sideboard = {
            name: int(count) - int(human_build.get(name, 0))
            for name, count in cards.items()
            if int(count) - int(human_build.get(name, 0)) > 0
        }
        deck = managym.Deck({str(k): int(v) for k, v in human_build.items()}, sideboard)
        colors = _trophy_colors(deck)
        pool_id = str(entry.get("id", "trophy"))[:8]
        label = f"{expansion} Trophy · {colors} · {pool_id}"
        by_split[split].append(NamedDeck(name=label, deck=deck, colors=colors))
    return by_split


def _pools_from_corpus_file(
    path: Path,
    *,
    only_splits: tuple[str, ...] | None = None,
    pool_id_override: str | None = None,
    label_override: str | None = None,
    set_code: str | None = None,
    set_name: str | None = None,
    format_name: str | None = None,
    source: str | None = None,
    policy_fit: str | None = None,
    released_at: str | None = None,
) -> list[DeckPool]:
    raw = json.loads(path.read_text(encoding="utf-8"))
    expansion = (
        set_code
        or (str(raw.get("expansion")).upper() if raw.get("expansion") else None)
        or "TLA"
    )
    allowed = set(only_splits) if only_splits is not None else {"held_out", "train"}
    by_split = _named_decks_from_entries(
        raw.get("pools") or (),
        expansion=expansion,
        allowed_splits=allowed,
    )
    out: list[DeckPool] = []
    if by_split.get("held_out"):
        resolved_id = pool_id_override or (
            "held-out" if expansion == "TLA" else expansion.lower()
        )
        resolved_label = label_override or (
            f"{expansion} Trophies · Held-out"
            if set_name is None
            else f"{set_name} ({expansion})"
        )
        out.append(
            DeckPool(
                id=resolved_id,
                label=resolved_label,
                decks=tuple(by_split["held_out"]),
                set_code=expansion,
                set_name=set_name
                or ("Avatar: The Last Airbender" if expansion == "TLA" else expansion),
                format=format_name or "Premier Draft",
                source=source or "17lands",
                policy_fit=policy_fit
                or ("trained" if expansion == "TLA" else "zero_shot"),
                released_at=released_at,
            )
        )
    if by_split.get("train"):
        out.append(
            DeckPool(
                id="train" if expansion == "TLA" else f"{expansion.lower()}-train",
                label=f"{expansion} Trophies · Train",
                decks=tuple(by_split["train"]),
                default_decklists="closed",
                set_code=expansion,
                set_name=set_name
                or ("Avatar: The Last Airbender" if expansion == "TLA" else expansion),
                format=format_name or "Premier Draft",
                source=source or "17lands",
                policy_fit=policy_fit
                or ("trained" if expansion == "TLA" else "zero_shot"),
                released_at=released_at,
            )
        )
    return out


_DEFAULT_POOLS_CACHE: list[DeckPool] | None = None


def _download_verified_pool(pool_url: str, pool_sha: str, cache_root: Path) -> Path:
    cache_root.mkdir(parents=True, exist_ok=True)
    dest = cache_root / pool_sha
    if dest.is_file() and hashlib.sha256(dest.read_bytes()).hexdigest() == pool_sha:
        return dest
    req = Request(pool_url, headers={"User-Agent": "managym-academy"})
    with urlopen(req, timeout=60, context=_ssl_context()) as resp:
        body = resp.read()
    if hashlib.sha256(body).hexdigest() != pool_sha:
        raise ValueError("Hosted deck pool SHA-256 mismatch.")
    with tempfile.NamedTemporaryFile(dir=cache_root, delete=False) as tmp:
        tmp.write(body)
        tmp_path = Path(tmp.name)
    tmp_path.replace(dest)
    return dest


def _fetch_hosted_index() -> dict[str, Any] | None:
    url = os.environ.get("ACADEMY_POLICIES_URL", DEFAULT_HOSTED_INDEX_URL)
    try:
        req = Request(url, headers={"User-Agent": "managym-academy"})
        with urlopen(req, timeout=8, context=_ssl_context()) as resp:
            payload = json.loads(resp.read().decode("utf-8"))
        return payload if isinstance(payload, dict) else None
    except (OSError, URLError, ValueError) as exc:
        _LOGGER.debug("Hosted deck pool index unavailable: %s", exc)
        return None


def _load_hosted_index_pools(index: dict[str, Any], cache_root: Path) -> list[DeckPool]:
    entries = [
        item
        for item in (index.get("deck_pools") or ())
        if isinstance(item, dict) and item.get("hosted") is True
    ]
    if not entries:
        return []
    loaded: list[DeckPool] = []
    seen_ids: set[str] = set()
    for item in entries:
        try:
            pool_sha = str(item["sha256"])
            pool_url = str(item["url"])
            path = _download_verified_pool(pool_url, pool_sha, cache_root)
            set_code = str(item.get("set_code") or "").upper() or None
            set_name = str(item.get("set_name") or "").strip() or None
            pool_id = str(item.get("pool_id") or "").strip() or None
            pools = _pools_from_corpus_file(
                path,
                only_splits=("held_out",),
                pool_id_override=pool_id,
                set_code=set_code,
                set_name=set_name,
                format_name=str(item.get("format") or "Premier Draft"),
                source=str(item.get("source") or "17lands"),
                policy_fit=str(item.get("policy_fit") or "zero_shot"),
                released_at=str(item.get("released_at") or "") or None,
            )
            for pool in pools:
                if pool.id not in seen_ids:
                    seen_ids.add(pool.id)
                    loaded.append(pool)
        except (KeyError, OSError, URLError, ValueError) as exc:
            _LOGGER.warning("Skipping hosted pool %s: %s", item.get("id"), exc)
    sealed = index.get("sealed_pools")
    if (
        isinstance(sealed, dict)
        and os.environ.get("ACADEMY_MODE", "").strip().lower() == "hosted"
    ):
        try:
            path = _download_verified_pool(sealed["url"], sealed["sha256"], cache_root)
            corpus = json.loads(path.read_bytes())
            if corpus["event_type"] != "Sealed" or corpus["split"] != "held_out":
                raise ValueError("Expected held-out Sealed pools")
            sets = corpus["sets"]
            loaded = [
                replace(
                    pool,
                    sealed=tuple(row["cards"] for row in sets[pool.set_code]["pools"]),
                )
                if pool.set_code in sets
                else pool
                for pool in loaded
            ]
        except (KeyError, TypeError, OSError, ValueError) as exc:
            _LOGGER.warning("Skipping hosted Sealed pools: %s", exc)
    return loaded


def _locate_or_fetch_trophy_corpus() -> Path | None:
    repo_candidate = (
        Path(__file__).resolve().parents[2]
        / "experiments"
        / "data"
        / "mtg409"
        / "pools-v2"
        / "corpus.json"
    )
    if repo_candidate.is_file():
        return repo_candidate
    cache_root = _cache_dir() / "sha256"
    cached = cache_root / _POOLS_V2_SHA256
    if (
        cached.is_file()
        and hashlib.sha256(cached.read_bytes()).hexdigest() == _POOLS_V2_SHA256
    ):
        return cached
    if not _hosted_pools_enabled():
        return None
    index = _fetch_hosted_index()
    if not index:
        return None
    default_pool_id = index.get("default_deck_pool")
    pool_entry = next(
        (
            item
            for item in (index.get("deck_pools") or ())
            if isinstance(item, dict) and item.get("id") == default_pool_id
        ),
        None,
    )
    if not pool_entry:
        return None
    try:
        return _download_verified_pool(
            str(pool_entry["url"]), str(pool_entry["sha256"]), cache_root
        )
    except (KeyError, OSError, URLError, ValueError) as exc:
        _LOGGER.debug("Hosted trophy pool unavailable: %s", exc)
        return None


def ensure_default_deck_pools() -> list[DeckPool]:
    """Load default 17Lands trophy pools (multi-format when hosted index is reachable)."""
    global _DEFAULT_POOLS_CACHE
    if _pools:
        return list(_pools.values())
    if _DEFAULT_POOLS_CACHE is not None:
        return list(_DEFAULT_POOLS_CACHE)
    if not _hosted_pools_enabled():
        return []

    is_hosted = os.environ.get("ACADEMY_MODE", "").strip().lower() == "hosted"
    cache_root = _cache_dir() / "sha256"
    loaded: list[DeckPool] = []

    index = _fetch_hosted_index()
    if index is not None:
        loaded = _load_hosted_index_pools(index, cache_root)

    if not loaded:
        path = _locate_or_fetch_trophy_corpus()
        if path is not None:
            only_splits = ("held_out",) if is_hosted else None
            try:
                loaded = _pools_from_corpus_file(path, only_splits=only_splits)
            except (OSError, ValueError) as exc:
                _LOGGER.warning(
                    "Could not load default trophy pools from %s: %s", path, exc
                )
                return []
    elif not is_hosted:
        # In full local mode, also expose local TLA train split when present on disk.
        repo_candidate = (
            Path(__file__).resolve().parents[2]
            / "experiments"
            / "data"
            / "mtg409"
            / "pools-v2"
            / "corpus.json"
        )
        if repo_candidate.is_file():
            try:
                train_pools = _pools_from_corpus_file(
                    repo_candidate, only_splits=("train",)
                )
                existing = {pool.id for pool in loaded}
                loaded.extend(p for p in train_pools if p.id not in existing)
            except (OSError, ValueError):
                pass

    _DEFAULT_POOLS_CACHE = loaded
    return list(loaded)
