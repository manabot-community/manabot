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

FROM python:3.13-bookworm AS engine
RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
ENV PATH=/root/.cargo/bin:$PATH
COPY --from=ghcr.io/astral-sh/uv:latest /uv /usr/local/bin/
WORKDIR /build
COPY managym/ managym/
COPY content/ content/
# Match the release staging project root for the wheel's data files.
RUN cp managym/pyproject.toml pyproject.toml
RUN sed -i 's|manifest-path = "Cargo.toml"|manifest-path = "managym/Cargo.toml"|; s|python-source = ".."|python-source = "."|' pyproject.toml
RUN rm managym/pyproject.toml
RUN cp managym/README.md README.md
RUN uv run --no-project --with maturin maturin build --release -i python3.13 -m managym/Cargo.toml -o /wheels
COPY pyproject.toml README.md LICENSE ./
COPY manabot/ manabot/
COPY managym/pyproject.toml managym/pyproject.toml
COPY docs/experiment-metrics.md docs/experiment-metrics.md
COPY protocol/experience-v1.schema.json protocol/experience-v1.schema.json
RUN uv build --no-sources --wheel --out-dir /wheels

FROM python:3.13-slim
WORKDIR /app
COPY --from=ghcr.io/astral-sh/uv:latest /uv /usr/local/bin/
COPY pyproject.toml uv.lock ./
COPY managym/pyproject.toml managym/pyproject.toml
COPY --from=engine /wheels /wheels
RUN uv sync --locked --no-default-groups --group play-runtime --no-install-workspace \
    && uv pip install --no-deps /wheels/*.whl
COPY deploy/play/asgi.py ./
COPY --from=web /build/academy/ui/build/ /app/frontend/
ENV ACADEMY_FRONTEND_DIR=/app/frontend
ENV ACADEMY_MODE=hosted
ENV ACADEMY_TRACES_DIR=/data/traces
ENV ACADEMY_CARD_ART_DIR=/data/card-art
ENV MANABOT_CACHE_DIR=/data/cache
ENV MANABOT_EVAL_DEVICE=cpu
ENV OMP_NUM_THREADS=2
RUN mkdir -p /data/traces /data/card-art /data/cache \
    && ACADEMY_WARMUP=0 ACADEMY_HOSTED_POLICIES=0 ACADEMY_HOSTED_POOLS=0 \
       uv run --no-sync python -c "import asgi; from managym.academy.extensions import bot_extension; assert bot_extension() is not None; assert (asgi.BUILD_DIR / 'index.html').is_file()"
EXPOSE 8000
CMD [".venv/bin/uvicorn", "asgi:app", "--host", "0.0.0.0", "--port", "8000"]
