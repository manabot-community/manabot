# syntax=docker/dockerfile:1
# Build the hosted SPA independently of the Academy server wheel.
# Build context: repository root; flyctl deploy . --config deploy/play/fly.toml --ha=false
FROM node:22-slim AS web
WORKDIR /build/academy/ui
COPY academy/ui/package.json academy/ui/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY managym/academy/packs/ /build/managym/academy/packs/
COPY managym/academy/fixtures/ /build/managym/academy/fixtures/
COPY academy/ui/ ./
RUN ACADEMY_STATIC_BUILD=1 npm run build

FROM python:3.13-bookworm AS builder
COPY --from=ghcr.io/astral-sh/uv:0.9.22 /uv /usr/local/bin/
WORKDIR /build

FROM builder AS engine
RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.98.1
ENV PATH=/root/.cargo/bin:$PATH
# Stage the Cargo workspace and the release project root. An empty __init__.py
# lets maturin build the mixed package before any Python sources enter the layer.
COPY managym/pyproject.toml managym/README.md ./
COPY managym/Cargo.toml managym/Cargo.lock managym/
COPY managym/src/ managym/src/
COPY managym/state/ managym/state/
COPY managym/cards/Cargo.toml managym/cards/build.rs managym/cards/
COPY managym/cards/src/ managym/cards/src/
COPY managym/cards/data/ managym/cards/data/
COPY managym/tests/support/ managym/tests/support/
# The scenario vocabulary is compiled into the engine with include_str!.
COPY managym/tests/fixtures/naming_vocabulary.json managym/tests/fixtures/
COPY managym/examples/ managym/examples/
COPY content/semantic/ content/semantic/
RUN sed -i 's|manifest-path = "Cargo.toml"|manifest-path = "managym/Cargo.toml"|; s|python-source = ".."|python-source = "."|' pyproject.toml \
    && touch managym/__init__.py
# A cached target may be newer than sources from another checkout. Refresh
# workspace timestamps on a native cache miss while reusing built dependencies.
RUN --mount=type=cache,target=/root/.cargo/registry \
    --mount=type=cache,target=/root/.cargo/git \
    --mount=type=cache,target=/build/managym/target,sharing=locked \
    find managym content -path managym/target -prune -o -type f -exec touch {} + \
    && uv run --no-project --with maturin==1.14.1 maturin build --release --locked \
       -i python3.13 -m managym/Cargo.toml -o /native \
    && uv run --no-project python -m zipfile -e /native/managym-*.whl /wheel

# Repack with a fresh RECORD, retaining the extension, Cargo.lock and Rust sources.
COPY managym/*.py managym/*.pyi managym/arena_ids.json /wheel/managym/
COPY managym/academy/ /wheel/managym/academy/
RUN mkdir /wheels \
    && find /wheel -name __pycache__ -prune -exec rm -rf {} + \
    && SOURCE_DATE_EPOCH=315532800 uv run --no-project --with wheel==0.48.0 wheel pack /wheel -d /wheels

FROM builder AS bot
COPY pyproject.toml README.md LICENSE ./
COPY content/semantic/ content/semantic/
COPY manabot/ manabot/
COPY managym/pyproject.toml managym/pyproject.toml
COPY docs/experiment-metrics.md docs/experiment-metrics.md
COPY protocol/experience-v1.schema.json protocol/experience-v1.schema.json
RUN uv build --no-sources --wheel --out-dir /wheels

FROM python:3.13-slim-bookworm
WORKDIR /app
COPY --from=builder /usr/local/bin/uv /usr/local/bin/
COPY pyproject.toml uv.lock ./
COPY managym/pyproject.toml managym/pyproject.toml
RUN uv sync --no-cache --locked --no-default-groups --group play-runtime --no-install-workspace
RUN --mount=from=engine,source=/wheels,target=/engine \
    --mount=from=bot,source=/wheels,target=/bot \
    uv pip install --no-cache --no-deps /engine/*.whl /bot/*.whl
COPY deploy/play/asgi.py ./
COPY --from=web /build/academy/ui/build/ /app/frontend/
ENV ACADEMY_FRONTEND_DIR=/app/frontend
ENV ACADEMY_MODE=hosted
ENV ACADEMY_TRACES_DIR=/data/traces
ENV ACADEMY_CARD_ART_DIR=/data/card-art
ENV MANABOT_CACHE_DIR=/data/cache
ENV MANABOT_EVAL_DEVICE=cpu
ENV OMP_NUM_THREADS=2
RUN ACADEMY_WARMUP=0 ACADEMY_HOSTED_POLICIES=0 ACADEMY_HOSTED_POOLS=0 uv run --no-sync python - <<'PY'
from pathlib import Path

import asgi
from managym import _managym
from managym.academy.extensions import bot_extension

assert Path(_managym.__file__).suffix == ".so"
assert bot_extension() is not None
assert asgi.BUILD_DIR == Path("/app/frontend")
assert (asgi.BUILD_DIR / "index.html").is_file()
PY
EXPOSE 8000
CMD [".venv/bin/uvicorn", "asgi:app", "--host", "0.0.0.0", "--port", "8000"]
