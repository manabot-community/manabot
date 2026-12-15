"""manabot.gg: homepage, static blog essays, canonical-host redirects and machine routes."""

import os
from pathlib import Path
from urllib.parse import quote

from fasthtml.common import *
from starlette.middleware.base import BaseHTTPMiddleware, RequestResponseEndpoint
from starlette.requests import Request
from starlette.responses import PlainTextResponse, RedirectResponse, Response
from starlette.routing import Mount, Route
from starlette.staticfiles import StaticFiles

CANONICAL_HOST = "manabot.gg"
BASE_URL = f"https://{CANONICAL_HOST}"
DISCORD_INVITE_URL = "https://discord.gg/f2YkMKequu"
REDIRECT_HOSTS = {
    "www.manabot.gg",
    "etudefantasia.com",
    "www.etudefantasia.com",
    "etudefantasia.gg",
    "www.etudefantasia.gg",
}

SITE_DIR = Path(__file__).parent
BLOG_DIR = SITE_DIR / "blog"
STATIC_DIR = SITE_DIR / "static"


class CanonicalHostMiddleware(BaseHTTPMiddleware):
    """301 the alternate domains onto the canonical host."""

    async def dispatch(
        self, request: Request, call_next: RequestResponseEndpoint
    ) -> Response:
        host = request.headers.get("host", "").split(":")[0].lower()
        if host in REDIRECT_HOSTS:
            # Starlette URL.path is decoded; retain encoded slashes in old links.
            raw_path = request.scope.get("raw_path")
            path = (
                raw_path.decode("ascii")
                if isinstance(raw_path, bytes)
                else quote(request.url.path, safe="/")
            )
            return RedirectResponse(
                str(
                    request.url.replace(
                        scheme="https", netloc=CANONICAL_HOST, path=path
                    )
                ),
                status_code=301,
            )
        response = await call_next(request)
        response.headers.setdefault(
            "Strict-Transport-Security", "max-age=31536000; includeSubDomains"
        )
        response.headers.setdefault("X-Content-Type-Options", "nosniff")
        response.headers.setdefault(
            "Referrer-Policy", "strict-origin-when-cross-origin"
        )
        return response


app = FastHTML(
    default_hdrs=False,
    canonical=False,
    sess_cls=None,
    secret_key="disabled",
)
app.add_middleware(CanonicalHostMiddleware)


async def _home_handler(request: Request) -> Response:
    return Response((SITE_DIR / "index.html").read_text(encoding="utf-8"), media_type="text/html")


async def _discord_handler(request: Request) -> Response:
    return RedirectResponse(DISCORD_INVITE_URL, status_code=302)


async def _robots_handler(request: Request) -> Response:
    return PlainTextResponse(
        f"User-agent: *\nAllow: /\n\nSitemap: {BASE_URL}/sitemap.xml\n"
    )


async def _sitemap_handler(request: Request) -> Response:
    urls = [f"{BASE_URL}/"] + [
        f"{BASE_URL}/blog/{p.stem}" for p in sorted(BLOG_DIR.glob("*.html"))
    ]
    body = (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n'
        + "".join(f"<url><loc>{u}</loc></url>\n" for u in urls)
        + "</urlset>\n"
    )
    return Response(body, media_type="application/xml")


async def _blog_handler(request: Request) -> Response:
    """Static essays, one self-contained HTML file per slug."""
    slug = request.path_params["slug"]
    f = BLOG_DIR / f"{slug}.html"
    if "/" in slug or ".." in slug or not f.is_file():
        return PlainTextResponse("Not found", status_code=404)
    return Response(f.read_text(encoding="utf-8"), media_type="text/html")


async def _healthz_handler(request: Request) -> Response:
    return PlainTextResponse("ok")


# Insert explicit routes ahead of FastHTML's catch-all handlers.
app.routes.insert(0, Mount("/static", app=StaticFiles(directory=STATIC_DIR), name="static"))
app.routes.insert(0, Route("/healthz", _healthz_handler, methods=["GET"]))
app.routes.insert(0, Route("/robots.txt", _robots_handler, methods=["GET"]))
app.routes.insert(0, Route("/sitemap.xml", _sitemap_handler, methods=["GET"]))
app.routes.insert(0, Route("/discord", _discord_handler, methods=["GET"]))
app.routes.insert(0, Route("/blog/{slug}", _blog_handler, methods=["GET"]))
app.routes.insert(0, Route("/", _home_handler, methods=["GET"]))


if __name__ == "__main__":
    import uvicorn

    uvicorn.run(app, host="0.0.0.0", port=int(os.environ.get("PORT", 5002)))
