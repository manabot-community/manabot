"""Hosted play entrypoint: Academy experience server plus the built Svelte SPA.

Wraps managym.academy.server's FastAPI app, adds security headers, warms the
default hosted policy and limited deck pool on startup, and mounts the static
SPA build on the same origin.
"""

from __future__ import annotations

import logging
import os
from pathlib import Path
import threading

from starlette.middleware.base import BaseHTTPMiddleware, RequestResponseEndpoint
from starlette.requests import Request
from starlette.responses import Response

from managym.academy.deck_pools import ensure_default_deck_pools, set_deck_pools
from managym.academy.opponent import default_opponent_id, policy_registry
from managym.academy.server import app
from managym.academy.site import SpaStaticFiles, frontend_directory

_LOGGER = logging.getLogger(__name__)
BUILD_DIR = frontend_directory()

for _env_var in ("ACADEMY_TRACES_DIR", "ACADEMY_CARD_ART_DIR", "MANABOT_CACHE_DIR"):
    _dir = os.environ.get(_env_var)
    if _dir:
        Path(_dir).mkdir(parents=True, exist_ok=True)


class SecurityHeadersMiddleware(BaseHTTPMiddleware):
    async def dispatch(
        self, request: Request, call_next: RequestResponseEndpoint
    ) -> Response:
        response = await call_next(request)
        response.headers.setdefault(
            "Strict-Transport-Security", "max-age=31536000; includeSubDomains"
        )
        response.headers.setdefault("X-Content-Type-Options", "nosniff")
        response.headers.setdefault(
            "Referrer-Policy", "strict-origin-when-cross-origin"
        )
        return response


def _warm_hosted_assets() -> None:
    """Preload the default limited deck pool and hosted policy weights."""
    try:
        pools = ensure_default_deck_pools()
        if pools:
            set_deck_pools(pools)
            held_out = next((p for p in pools if p.id == "held-out"), None)
            _LOGGER.info(
                "Hosted deck pools loaded (%d pools; held-out=%d decks)",
                len(pools),
                len(held_out.decks) if held_out is not None else 0,
            )
    except Exception:  # noqa: BLE001
        _LOGGER.exception("Failed to warm hosted deck pools")
        return

    try:
        registry = policy_registry()
        default_id = default_opponent_id(registry)
        if default_id in ("random", "passive"):
            return
        descriptor = registry.descriptor(default_id.removeprefix("policy:"))
        held_out = next((p for p in pools if p.id == "held-out"), None)
        if held_out is None or not held_out.decks:
            return
        import managym

        sample_deck = held_out.decks[0].deck
        setup = [
            managym.PlayerConfig("A", sample_deck.main, sample_deck.sideboard),
            managym.PlayerConfig("B", sample_deck.main, sample_deck.sideboard),
        ]
        runner = registry.load(descriptor.id, setup, seat=1, seed=0)
        runner.close()
        _LOGGER.info("Warmed hosted default policy: %s", descriptor.name)
    except Exception:  # noqa: BLE001
        _LOGGER.exception("Failed to warm hosted default policy")


@app.on_event("startup")
async def _startup_warmup() -> None:
    if os.environ.get("ACADEMY_WARMUP", "1").strip().lower() in (
        "0",
        "false",
        "no",
        "off",
    ):
        return
    threading.Thread(
        target=_warm_hosted_assets, name="hosted-warmup", daemon=True
    ).start()


app.add_middleware(SecurityHeadersMiddleware)
if BUILD_DIR.is_dir():
    app.mount("/", SpaStaticFiles(directory=BUILD_DIR, html=True), name="frontend")
