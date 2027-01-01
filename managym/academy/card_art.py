"""Same-origin Scryfall art, cached by printing with procedural fallback.

Open decks warm board crops in the background. Visible requests share those
downloads by path, with a separate limit for the image CDN. Only the credits
panel needs the paced API, and only for printings with a local image.
"""

from collections.abc import Callable, Iterable
from dataclasses import dataclass, field
from functools import cache
from http.client import HTTPException
import json
import os
from pathlib import Path
import tempfile
from threading import BoundedSemaphore, Lock, Thread
from time import monotonic, sleep
from typing import Literal, TypedDict
from urllib.error import HTTPError
from urllib.request import Request, urlopen

import managym
from managym.academy.card_faces import (
    CardRequest,
    art_slug,
    card_matches,
)


class ArtCredit(TypedDict):
    artist: str
    source: str
    copyright: str


CARD_BACK = (
    "https://backs.scryfall.io/normal/0/a/0aeebaf5-8c7d-4636-9e82-8c27447861f7.jpg"
)
RETRY_SECONDS = 5
IMAGE_CONCURRENCY = 4
# https://scryfall.com/docs/api/rate-limits — /cards/{id} allows 10/s.
# Direct *.scryfall.io files are exempt. A 429 pauses API access for 30s.
API_SPACING_SECONDS = 0.1
API_COOLDOWN_SECONDS = 30


@dataclass
class _CacheEntry:
    lock: Lock = field(default_factory=Lock)
    retry_at: float = 0.0


def printing(
    slug: str, request: CardRequest, catalog: Path | None = None
) -> str | None:
    match = card_matches([slug], request, catalog, by_slug=True).get(slug)
    return match.printing if match else None


def _ssl_context() -> object:
    import ssl

    try:
        import certifi

        ctx = ssl.create_default_context(cafile=certifi.where())
    except ImportError:
        ctx = ssl.create_default_context()
    ctx.minimum_version = ssl.TLSVersion.TLSv1_3
    return ctx


def _fetch(url: str, accept: str) -> bytes:
    request = Request(
        url,
        headers={
            "User-Agent": f"managym-academy/{managym.__version__}",
            "Accept": accept,
        },
    )
    with urlopen(request, timeout=8, context=_ssl_context()) as response:
        return response.read()


class CardArt:
    """A directory of `<id>-<kind>.jpg` images and `<id>.json` credits."""

    def __init__(
        self,
        directory: Path,
        *,
        enabled: bool = True,
        fetch: Callable[[str, str], bytes] = _fetch,
    ) -> None:
        self.directory = directory
        self.enabled = enabled
        self.fetch = fetch
        self._entries: dict[Path, _CacheEntry] = {}
        self._images = BoundedSemaphore(IMAGE_CONCURRENCY)
        self._api = Lock()
        self._next_request = 0.0
        self._warm_lock = Lock()
        self._pending: dict[str, None] = {}
        self._workers = 0

    def warm(self, names: Iterable[str]) -> None:
        """Queue open deck entries without waiting for catalog or network I/O."""
        if not self.enabled:
            return
        with self._warm_lock:
            # Prefer the latest deal and reserve half the slots for visible cards.
            self._pending.update(dict.fromkeys(names))
            while self._workers < min(len(self._pending), IMAGE_CONCURRENCY // 2):
                self._workers += 1
                Thread(target=self._warm, name="card-art", daemon=True).start()

    def _warm(self) -> None:
        while True:
            with self._warm_lock:
                if not self._pending:
                    self._workers -= 1
                    return
                name, _ = self._pending.popitem()
            self.image(art_slug(name), "art", "card")

    def _image_path(self, identity: str, kind: str) -> Path:
        return self.directory / f"{identity}-{kind}.jpg"

    def image(
        self,
        slug: str,
        kind: Literal["art", "full"],
        request: CardRequest = "object",
        *,
        catalog: Path | None = None,
    ) -> Path | None:
        if not self.enabled:
            return None
        identity = printing(slug, request, catalog)
        if identity is None:
            return None
        size = "art_crop" if kind == "art" else "normal"
        return self._image(
            self._image_path(identity, kind),
            f"https://cards.scryfall.io/{size}/front/{identity[0]}/{identity[1]}/{identity}.jpg",
        )

    def back(self) -> Path | None:
        return self._image(self.directory / "back-back.jpg", CARD_BACK)

    def credits(
        self,
        targets: list[str],
        request: CardRequest = "object",
        *,
        catalog: Path | None = None,
    ) -> dict[str, ArtCredit]:
        """Resolve missing credits only for requested names or definition keys."""
        result: dict[str, ArtCredit] = {}
        if not self.enabled:
            return result
        lookups = {
            target: target if request == "key" else art_slug(target)
            for target in targets
        }
        matches = card_matches(lookups.values(), request, catalog, by_slug=True)
        for target, lookup in lookups.items():
            match = matches.get(lookup)
            if match is None or match.printing is None:
                continue
            identity = match.printing
            path = self.directory / f"{identity}.json"
            if not path.is_file() and not any(
                self._image_path(identity, kind).is_file() for kind in ("art", "full")
            ):
                continue
            if self._cached(path, lambda: self._credit(identity)) is None:
                continue
            try:
                body = json.loads(path.read_bytes())
            except (OSError, ValueError):
                continue
            if isinstance(body, dict) and all(
                isinstance(body.get(key), str) for key in ArtCredit.__annotations__
            ):
                result[target] = ArtCredit(
                    artist=body["artist"],
                    source=body["source"],
                    copyright=body["copyright"],
                )
        return result

    def _cached(self, path: Path, load: Callable[[], bytes]) -> Path | None:
        if path.is_file():
            return path
        entry = self._entries.setdefault(path, _CacheEntry())
        with entry.lock:
            if path.is_file():
                return path
            if entry.retry_at > monotonic():
                return None
            try:
                self._write(path, load())
                return path
            except (OSError, HTTPException, ValueError, KeyError, TypeError):
                entry.retry_at = monotonic() + RETRY_SECONDS
                return None

    def _image(self, path: Path, url: str) -> Path | None:
        def load() -> bytes:
            with self._images:
                body = self.fetch(url, "image/jpeg")
            if not body.startswith(b"\xff\xd8"):
                raise ValueError("not a JPEG")
            return body

        return self._cached(path, load) if self.enabled else None

    def _credit(self, identity: str) -> bytes:
        with self._api:
            delay = self._next_request - monotonic()
            if delay > API_SPACING_SECONDS:
                raise OSError("Scryfall API cooling down")
            if delay > 0:
                sleep(delay)
            self._next_request = monotonic() + API_SPACING_SECONDS
            try:
                data = self.fetch(
                    f"https://api.scryfall.com/cards/{identity}", "application/json"
                )
            except HTTPError as exc:
                if exc.code == 429:
                    self._next_request = monotonic() + API_COOLDOWN_SECONDS
                raise
            except (OSError, HTTPException):
                # Avoid a timeout for every card when the API is offline.
                self._next_request = monotonic() + RETRY_SECONDS
                raise
        card = json.loads(data)
        artist = card.get("artist") if isinstance(card, dict) else None
        if not artist:
            match card:
                case {"card_faces": [{"artist": first}, *_]}:
                    artist = first
        if not isinstance(artist, str):
            raise ValueError("missing artist")
        credit = ArtCredit(
            artist=artist,
            source=f"https://scryfall.com/search?q=id%3A{identity}",
            copyright="© Wizards of the Coast LLC",
        )
        return json.dumps(credit).encode()

    def _write(self, path: Path, body: bytes) -> None:
        self.directory.mkdir(parents=True, exist_ok=True)
        with tempfile.NamedTemporaryFile(dir=self.directory, delete=False) as stream:
            temporary = Path(stream.name)
            try:
                stream.write(body)
                stream.close()
                temporary.replace(path)
            finally:
                temporary.unlink(missing_ok=True)


@cache
def card_art() -> CardArt:
    root = Path(os.environ.get("XDG_CACHE_HOME", str(Path.home() / ".cache")))
    return CardArt(
        Path(os.environ.get("ACADEMY_CARD_ART_DIR", str(root / "managym/card-art"))),
        enabled=os.environ.get("ACADEMY_CARD_ART", "on").lower() != "off",
    )
