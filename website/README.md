# Manabot website

The site for [manabot.gg](https://manabot.gg): a FastHTML app, deployed on
Fly.io (`fantasia-website`), that serves the homepage (`index.html`), static
essays in `blog/`, bundled Velvet Green theme assets, brand marks, and OFL
fonts in `static/`, `/discord`, `robots.txt`, `sitemap.xml`, and `/healthz`.

`manabot.gg` is canonical; `www.manabot.gg`, `etudefantasia.com`,
`etudefantasia.gg`, and their `www.` variants 301 onto it, preserving encoded
paths and queries. DNS lives in Cloudflare; certificates are issued by Fly
(see `deploy/academy-fly.sh` at the repo root for operations).

## Develop

```bash
cd website
uv run --extra test pytest         # smoke + design-system tests
uv run python main.py              # serve on :5002
```

## Deploy

```bash
deploy/academy-fly.sh deploy       # from the repo root
```
