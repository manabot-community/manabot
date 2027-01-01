"""Same-origin art and open deck warmup with no test network."""

from concurrent.futures import ThreadPoolExecutor
import importlib.metadata
import io
import json
from pathlib import Path
from threading import Event, Lock
from urllib.error import HTTPError
from urllib.request import Request

from fastapi.testclient import TestClient
import pytest

from manabot.verify.text_observation import priority_root
import managym
from managym import recording
from managym.academy import card_art, server
from managym.academy.card_art import CardArt, art_slug, printing
from managym.experience_projection import decision_surface_view

JPEG = b"\xff\xd8test-image"
NAME = "Aang's Iceberg"


AJANI_CARD = "f70d1452-6b61-4c63-841f-4256ac498e9f"
AJANI_TOKEN = "b0819e8e-fb7e-43c7-a7cf-d768f43193ac"


def test_a_name_a_card_and_a_token_share_shows_the_card_only_to_a_deck_entry() -> None:
    """Ajani's Pridemate the card and the token have their own printings. A
    deck entry shows the card's; a permanent of that name, which may be the
    token or a copy of the card, shows neither."""
    assert printing("m11.ajanis_pridemate", "key") == AJANI_CARD
    assert printing("token.ajanis_pridemate", "key") == AJANI_TOKEN
    slug = art_slug("Ajani's Pridemate")
    assert printing(slug, "card") == AJANI_CARD
    assert printing(slug, "object") is None
    assert printing(art_slug("Tarmogoyf"), "object") is None
    assert printing(art_slug("Cadet"), "card") is None
    assert printing(art_slug("Cadet"), "object")


def test_same_named_tokens_have_distinct_printings_by_key() -> None:
    assert (
        printing("token.beast_3_3_g", "key") == "d02d5670-fff3-4011-8e45-e6843e4e8988"
    )
    assert (
        printing("token.beast_4_4_g", "key") == "ce45e037-5efb-4735-afee-12d7dc3127d1"
    )
    assert printing("token.beast_4_4_g_trample", "key") == (
        "859bda9a-fa90-4ad3-b0c1-6fc62e27c12f"
    )
    assert (
        printing("token.goblin_1_1_br", "key") == "6139a45d-ebc7-4bca-8c13-73c85ea5fe0d"
    )
    assert (
        printing("token.goblin_1_1_r", "key") == "fbd728ed-d5dc-44b3-9159-6c86cab3be0c"
    )
    assert printing(art_slug("Beast Token"), "object") is None
    assert printing(art_slug("Beast"), "object") is None
    ally = printing(art_slug("Ally Token"), "object")
    assert ally and printing(art_slug("Ally"), "object") == ally


def test_credits_follow_the_art_each_request_shows(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    for identity, artist in [
        (AJANI_CARD, "Card Artist"),
        (AJANI_TOKEN, "Token Artist"),
    ]:
        (tmp_path / f"{identity}.json").write_text(
            json.dumps({"artist": artist, "source": "s", "copyright": "c"})
        )
    art = CardArt(tmp_path, fetch=_fetch)
    monkeypatch.setattr(server, "card_art", lambda: art)
    name = "Ajani's Pridemate"
    with TestClient(server.app) as client:
        seen = client.get("/api/card-art/credits", params={"names": name}).json()
        deck = client.get("/api/card-art/credits", params={"cards": name}).json()
        assert client.get(f"/api/card-art/art/{art_slug(name)}.jpg").status_code == 204
    assert seen == {}
    assert deck[name]["artist"] == "Card Artist"


def test_visible_monk_keys_resolve_faces_art_and_credits(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    white, red = "token.monk_1_1_w_prowess", "token.monk"
    printings = {
        white: "633d2d10-def7-426f-8496-ed6b45684299",
        red: "388180bd-cc96-4b18-9ddd-18a3f7e06282",
    }
    artists = {printings[white]: "White Monk Artist", printings[red]: "Red Monk Artist"}

    def fetch(url: str, accept: str) -> bytes:
        identity = url.rsplit("/", 1)[1].removesuffix(".jpg")
        if accept == "application/json":
            return json.dumps({"artist": artists[identity]}).encode()
        assert accept == "image/jpeg"
        return JPEG + identity.encode()

    art = CardArt(tmp_path, fetch=fetch)
    monkeypatch.setattr(server, "card_art", lambda: art)
    env = priority_root(("Manifest Dread",), ("Forest", "Forest", "Llanowar Elves"))
    seat = env.current_agent_index()
    assert seat is not None
    action = managym.ActionEnum
    for kind in (
        action.PRIORITY_CAST_SPELL,
        action.TAP_FOR_COST,
        action.TAP_FOR_COST,
        action.PRIORITY_PASS_PRIORITY,
        action.PRIORITY_PASS_PRIORITY,
        action.SELECT_CARD,
    ):
        actor = env.current_agent_index()
        assert actor is not None
        actions = env.observation_for_player(actor).action_space.actions
        env.step(
            next(i for i, choice in enumerate(actions) if choice.action_type == kind)
        )
    env.edit_game_state(
        [managym.GameStateEdit.create_token(key, seat) for key in printings]
    )
    for viewer, side in ((seat, "agent"), (1 - seat, "opponent")):
        battlefield = decision_surface_view(env, viewer)[side]["battlefield"]
        (manifest,) = [p for p in battlefield if p.get("face_down")]
        assert "definition_key" not in manifest
        monks = [p for p in battlefield if p["name"] == "Monk Token"]
        assert [p["keyword_abilities"] for p in monks] == [[{"label": "Prowess"}]] * 2
        keys = [p["definition_key"] for p in monks]
        assert set(keys) == printings.keys()

    with TestClient(server.app) as client:
        faces = client.get("/api/card-faces", params={"names": keys, "of": "key"})
        assert faces.status_code == 200
        assert faces.json() == {
            key: {
                "cost": "",
                "colors": [color],
                "type_line": "Token Creature — Monk",
                "keywords": [],
                "power": 1,
                "toughness": 1,
            }
            for key, color in ((white, "W"), (red, "R"))
        }
        for key in keys:
            image = client.get(f"/api/card-art/art/{key}.jpg", params={"of": "key"})
            assert image.status_code == 200
            assert image.headers["content-type"] == "image/jpeg"
            assert image.content == JPEG + printings[key].encode()
        credits = client.get("/api/card-art/credits", params={"keys": keys})
        assert credits.status_code == 200
        assert credits.headers["cache-control"] == "no-store"
        assert {key: credit["artist"] for key, credit in credits.json().items()} == {
            key: artists[identity] for key, identity in printings.items()
        }


def test_key_requests_skip_unprinted_and_unknown_art(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    def unexpected(url: str, accept: str) -> bytes:
        pytest.fail("A key without a printing must never fetch art")

    art = CardArt(tmp_path, fetch=unexpected)
    monkeypatch.setattr(server, "card_art", lambda: art)
    soldier = "token.soldier_haste"
    unknown = art_slug(NAME)
    malformed = r"..\unknown"
    keys = [soldier, unknown, malformed]
    with TestClient(server.app) as client:
        faces = client.get("/api/card-faces", params={"names": keys, "of": "key"})
        assert faces.json() == {
            soldier: {
                "cost": "",
                "colors": ["R"],
                "type_line": "Token Creature — Soldier",
                "keywords": ["haste"],
                "power": 1,
                "toughness": 1,
            }
        }
        for slug in (soldier, unknown, "..%5Cunknown"):
            image = client.get(f"/api/card-art/art/{slug}.jpg", params={"of": "key"})
            assert image.status_code == 204
        assert client.get("/api/card-art/credits", params={"keys": keys}).json() == {}


def _fetch(url: str, accept: str) -> bytes:
    if accept == "application/json":
        return json.dumps({"artist": "Test Artist"}).encode()
    return JPEG


def test_art_miss_hit_full_and_credits_are_scoped(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    art = CardArt(tmp_path, fetch=_fetch)
    monkeypatch.setattr(server, "card_art", lambda: art)
    slug = art_slug(NAME)
    with TestClient(server.app) as client:
        response = client.get(f"/api/card-art/art/{slug}.jpg")
        assert response.status_code == 200
        assert response.headers["content-type"] == "image/jpeg"
        assert response.content == JPEG
        assert (
            response.headers["cache-control"] == "public, max-age=31536000, immutable"
        )
        etag = response.headers["etag"]
        unchanged = client.get(
            f"/api/card-art/art/{slug}.jpg", headers={"If-None-Match": etag}
        )
        assert unchanged.status_code == 304 and not unchanged.content

        def offline(url: str, accept: str) -> bytes:
            raise AssertionError("cache hit must not fetch")

        assert client.get("/api/card-art/credits").json() == {}
        credits = client.get("/api/card-art/credits", params={"names": NAME}).json()
        assert credits[NAME]["artist"] == "Test Artist"
        art.fetch = offline
        assert client.get(f"/api/card-art/art/{slug}.jpg").content == JPEG
        assert (
            client.get("/api/card-art/credits", params={"names": NAME}).json()
            == credits
        )
        assert (
            client.get("/api/card-art/credits", params={"names": "Other card"}).json()
            == {}
        )
        art.fetch = _fetch
        assert client.get(f"/api/card-art/full/{slug}.jpg").content == JPEG
        back = client.get("/api/card-art/back.jpg")
        assert back.content == JPEG and "immutable" in back.headers["cache-control"]
        assert client.get("/api/card-art/art/unknown.jpg").status_code == 204
        assert (
            client.get("/api/card-art/art/aang-and-la-ocean-s-fury.jpg").status_code
            == 204
        )
        assert client.get("/api/card-art/art/zeppelin.jpg").status_code == 204


def test_cold_images_overlap_once_per_path_and_warm_hits_bypass_the_limit(
    tmp_path: Path,
) -> None:
    started, release = Event(), Event()
    lock = Lock()
    urls: list[str] = []
    active = peak = 0

    def fetch(url: str, accept: str) -> bytes:
        nonlocal active, peak
        assert accept == "image/jpeg"
        with lock:
            urls.append(url)
            active += 1
            peak = max(peak, active)
            if active == card_art.IMAGE_CONCURRENCY:
                started.set()
        assert release.wait(10)
        with lock:
            active -= 1
        return JPEG

    art = CardArt(tmp_path, fetch=fetch)
    warm = tmp_path / f"{AJANI_CARD}-art.jpg"
    warm.write_bytes(JPEG)
    slugs = ["Forest", "Island", "Mountain", "Swamp", "Plains"]
    with ThreadPoolExecutor(8) as pool:
        cold = [
            pool.submit(art.image, art_slug(name), "art", "card")
            for name in [*slugs, "Forest"]
        ]
        try:
            assert started.wait(5)
            hit = pool.submit(art.image, "m11.ajanis_pridemate", "art", "key")
            assert hit.result(timeout=3) == warm
        finally:
            release.set()
        assert all(task.result() for task in cold)
    assert peak == card_art.IMAGE_CONCURRENCY
    assert len(urls) == len(set(urls)) == len(slugs)


def test_credits_are_lazy_and_a_stalled_credit_cannot_block_images(
    tmp_path: Path,
) -> None:
    started, release = Event(), Event()

    def fetch(url: str, accept: str) -> bytes:
        if accept == "application/json":
            started.set()
            assert release.wait(10)
            return b'{"card_faces":[{"artist":"Front"}]}'
        return JPEG

    art = CardArt(tmp_path, fetch=fetch)
    slug = art_slug(NAME)
    assert art.credits([NAME]) == {}
    assert art.image(slug, "art")
    assert not started.is_set()
    with ThreadPoolExecutor(2) as pool:
        credits = pool.submit(art.credits, [NAME])
        try:
            assert started.wait(5)
            assert pool.submit(art.image, slug, "full").result(timeout=3)
        finally:
            release.set()
        assert credits.result()[NAME]["artist"] == "Front"


def test_transient_failure_returns_uncacheable_fallback_and_retries_soon(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    now = 100.0
    monkeypatch.setattr(card_art, "monotonic", lambda: now)
    calls = 0

    def fetch(url: str, accept: str) -> bytes:
        nonlocal calls
        calls += 1
        if calls == 1:
            raise HTTPError(url, 502, "Bad Gateway", {}, None)
        return JPEG

    art = CardArt(tmp_path, fetch=fetch)
    monkeypatch.setattr(server, "card_art", lambda: art)
    url = f"/api/card-art/art/{art_slug(NAME)}.jpg"
    with TestClient(server.app) as client:
        response = client.get(url)
        assert response.status_code == 204 and not response.content
        assert response.headers["cache-control"] == "no-store"
        assert client.get(url).status_code == 204
        assert calls == 1
        now += 6
        assert client.get(url).content == JPEG
        assert calls == 2


def test_api_pacing_and_rate_limit_do_not_apply_to_the_cdn(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    now = 100.0
    calls: list[float] = []

    def advance(seconds: float) -> None:
        nonlocal now
        now += seconds

    def fetch(url: str, accept: str) -> bytes:
        if accept == "application/json":
            calls.append(now)
            if len(calls) == 2:
                raise HTTPError(url, 429, "Too Many Requests", {}, None)
        return _fetch(url, accept)

    monkeypatch.setattr(card_art, "monotonic", lambda: now)
    monkeypatch.setattr(card_art, "sleep", advance)
    art = CardArt(tmp_path, fetch=fetch)
    for name in ("Forest", "Island", "Plains"):
        assert art.image(art_slug(name), "art", "card")
    assert list(art.credits(["Forest", "Island"], "card")) == ["Forest"]
    assert calls == pytest.approx([100, 100.1])
    advance(20)
    assert art.credits(["Plains"], "card") == {}
    assert art.back()
    assert now == pytest.approx(120.1)
    advance(10)
    assert art.credits(["Island"], "card")
    assert calls == pytest.approx([100, 100.1, 130.1])


def test_open_deal_warms_both_decks_without_waiting_for_art(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    started, release = Event(), Event()
    fetched: list[str] = []

    def fetch(url: str, accept: str) -> bytes:
        assert accept == "image/jpeg"
        fetched.append(url.rsplit("/", 1)[1])
        if len(fetched) == 2:
            started.set()
        assert release.wait(10)
        return JPEG

    art = CardArt(tmp_path / "art", fetch=fetch)
    monkeypatch.setattr(server, "card_art", lambda: art)
    game = server.GameSession(tmp_path)
    config = {
        "hero_deck": {"Island": 40},
        "villain_deck": {"Forest": 40},
        "villain_type": "random",
        "seed": 5,
    }
    game.new_game({**config, "decklists": "closed"})
    assert fetched == []
    try:
        assert game.new_game(config)["type"] == "observation"
        assert started.wait(5)
    finally:
        release.set()
        game.release()
    for slug in ("island", "forest"):
        assert art.image(slug, "art", "card")
    assert sorted(fetched) == sorted(
        f"{printing(slug, 'card')}.jpg" for slug in ("island", "forest")
    )


def test_off_switch_never_fetches(tmp_path: Path) -> None:
    def unexpected(url: str, accept: str) -> bytes:
        raise AssertionError("art disabled")

    art = CardArt(tmp_path, enabled=False, fetch=unexpected)
    art.warm([NAME])
    assert art.image(art_slug(NAME), "full") is None
    assert art.back() is None
    assert art.credits([NAME]) == {}


def test_seeded_cache_works_without_fetcher(tmp_path: Path) -> None:
    identity = printing(art_slug(NAME), "object")
    (tmp_path / f"{identity}-art.jpg").write_bytes(JPEG)

    def unexpected(url: str, accept: str) -> bytes:
        raise AssertionError("seeded cache fetched")

    art = CardArt(tmp_path, fetch=unexpected)
    assert art.image(art_slug(NAME), "art").read_bytes() == JPEG


def _without_installed_metadata(monkeypatch: pytest.MonkeyPatch) -> None:
    """A source launch: no `managym` distribution metadata on the path."""
    distribution = importlib.metadata.distribution

    def missing_distribution(name: str) -> importlib.metadata.Distribution:
        if name == "managym":
            raise importlib.metadata.PackageNotFoundError(name)
        return distribution(name)

    monkeypatch.setattr(importlib.metadata, "distribution", missing_distribution)


def test_source_launch_fetches_uncached_art(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    _without_installed_metadata(monkeypatch)
    requests: list[Request] = []

    def scryfall(
        request: Request, timeout: float, context: object = None
    ) -> io.BytesIO:
        requests.append(request)
        if request.get_header("Accept") == "application/json":
            return io.BytesIO(json.dumps({"artist": "Test Artist"}).encode())
        return io.BytesIO(JPEG)

    monkeypatch.setattr(card_art, "urlopen", scryfall)
    art = CardArt(tmp_path)
    monkeypatch.setattr(server, "card_art", lambda: art)
    with TestClient(server.app) as client:
        response = client.get(f"/api/card-art/full/{art_slug(NAME)}.jpg")
    assert response.status_code == 200
    assert response.headers["content-type"] == "image/jpeg"
    assert response.content == JPEG
    assert [request.get_header("Accept") for request in requests] == ["image/jpeg"]
    assert {request.get_header("User-agent") for request in requests} == {
        f"managym-academy/{managym.__version__}"
    }


def test_source_launch_records_the_engine_version(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    _without_installed_metadata(monkeypatch)
    assert managym.__version__ == managym._managym.__version__
    identities = recording.runtime_identities.__wrapped__()
    assert identities["managym_version"] == managym.__version__


def test_a_retired_token_name_reads_its_current_printing() -> None:
    def shown(name: str) -> str | None:
        return printing(art_slug(name), "object")

    assert shown("Ally") == shown("Ally Token")
    assert shown("Treasure") == shown("Treasure Token")
    assert shown("Island Token") is None
