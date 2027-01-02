"""Smoke tests: homepage, blog essays, static brand assets, redirects, and probes."""

from pathlib import Path
import sys
import tomllib
from xml.etree import ElementTree

import pytest
from starlette.testclient import TestClient

sys.path.insert(0, str(Path(__file__).parent.parent))

from main import DISCORD_INVITE_URL, app


@pytest.fixture
def client() -> TestClient:
    return TestClient(app, base_url="http://manabot.gg")


def test_homepage_serves(client: TestClient) -> None:
    r = client.get("/", follow_redirects=False)
    assert r.status_code == 200
    assert "text/html" in r.headers["content-type"]
    assert "Free, open-source engine built for training superhuman Magic: The Gathering agents." in r.text
    assert "/static/manabot-mark.svg" in r.text
    assert "/static/favicon.svg" in r.text
    assert "/static/media/academy-selfplay.mp4" in r.text
    assert "/static/media/academy-selfplay-poster.jpg" in r.text
    assert "https://manabot.gg/static/og-card.png" in r.text
    assert "https://play.manabot.gg/" in r.text
    assert '<a href="#local">' not in r.text
    assert "https://lab.manabot.gg/" in r.text
    assert "/discord" in r.text
    assert "/blog/lol-cube-kickoff" in r.text
    assert "Fan Content Policy" in r.text
    assert "Ask a Bot" in r.text
    assert "17Lands" in r.text
    assert "Scene policies" not in r.text


def test_discord_redirect(client: TestClient) -> None:
    r = client.get("/discord", follow_redirects=False)
    assert r.status_code == 302
    assert r.headers["location"] == DISCORD_INVITE_URL


def test_blog_post_serves(client: TestClient) -> None:
    r = client.get("/blog/lol-cube-kickoff")
    assert r.status_code == 200
    assert "Rotisserie Drafting" in r.text


def test_static_assets_serve(client: TestClient) -> None:
    for path in (
        "/static/site.css",
        "/static/site.js",
        "/static/favicon.svg",
        "/static/favicon-32.png",
        "/static/apple-touch-icon.png",
        "/static/manabot-mark.svg",
        "/static/og-card.png",
        "/static/fonts/libre-baskerville-400.woff2",
        "/static/fonts/atkinson-next.woff2",
        "/static/fonts/spline-sans-mono.woff2",
        "/static/fonts/sora-600.woff2",
        "/static/media/academy-selfplay.mp4",
        "/static/media/academy-selfplay.webm",
        "/static/media/academy-selfplay-poster.jpg",
    ):
        r = client.get(path)
        assert r.status_code == 200, path
        assert len(r.content) > 0, path


@pytest.mark.parametrize(
    "host", ["manabot.gg", "fantasia-website.fly.dev", "localhost:5002"]
)
def test_healthz_plain_response(client: TestClient, host: str) -> None:
    r = client.get("/healthz", headers={"host": host}, follow_redirects=False)
    assert r.status_code == 200
    assert r.content == b"ok"
    assert r.headers["content-type"] == "text/plain; charset=utf-8"
    assert "location" not in r.headers


def test_fly_healthz_probe(client: TestClient) -> None:
    config = tomllib.loads((Path(__file__).parent.parent / "fly.toml").read_text())
    for check in config["http_service"]["checks"]:
        assert check["path"] == "/healthz"
        r = client.request(check["method"], check["path"], follow_redirects=False)
        assert r.status_code == 200
        assert r.content == b"ok"


def test_robots_and_sitemap(client: TestClient) -> None:
    robots = client.get("/robots.txt")
    assert robots.status_code == 200
    assert "https://manabot.gg/sitemap.xml" in robots.text
    sitemap = client.get("/sitemap.xml")
    assert sitemap.status_code == 200
    root = ElementTree.fromstring(sitemap.content)
    namespace = "{http://www.sitemaps.org/schemas/sitemap/0.9}"
    assert root.tag == f"{namespace}urlset"
    assert [loc.text for loc in root.findall(f"{namespace}url/{namespace}loc")] == [
        "https://manabot.gg/",
        "https://manabot.gg/blog/lol-cube-kickoff",
    ]


@pytest.mark.parametrize(
    "host",
    [
        "www.manabot.gg",
        "etudefantasia.com",
        "www.etudefantasia.com",
        "etudefantasia.gg",
        "www.etudefantasia.gg",
    ],
)
def test_alternate_hosts_redirect(client: TestClient, host: str) -> None:
    r = client.get("/", headers={"host": host}, follow_redirects=False)
    assert r.status_code == 301
    assert r.headers["location"] == "https://manabot.gg/"


@pytest.mark.parametrize("host", ["etude.gg", "www.etude.gg"])
def test_etude_gg_does_not_redirect_to_manabot(client: TestClient, host: str) -> None:
    r = client.get("/", headers={"host": host}, follow_redirects=False)
    assert r.status_code == 200
    assert "location" not in r.headers


def test_fly_host_serves_directly(client: TestClient) -> None:
    r = client.get(
        "/", headers={"host": "fantasia-website.fly.dev"}, follow_redirects=False
    )
    assert r.status_code == 200


@pytest.mark.parametrize(
    "host", ["www.manabot.gg", "etudefantasia.com", "etudefantasia.gg"]
)
@pytest.mark.parametrize(
    "path",
    [
        "/blog/lol-cube-kickoff?from=old&tag=a&tag=b",
        "/a%2Fb/space%20here?q=a%2Bb&next=https%3A%2F%2Fexample.com",
    ],
)
def test_redirect_preserves_encoded_path_and_query(
    client: TestClient, host: str, path: str
) -> None:
    response = client.get(path, headers={"host": host}, follow_redirects=False)
    assert response.status_code == 301
    assert response.headers["location"] == f"https://manabot.gg{path}"
