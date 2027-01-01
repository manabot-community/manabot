"""Time Play decisions inside an isolated Linux Play image, without starting ASGI.

Run with the hosted CPU and thread settings, e.g.
uv run --no-sync python -u bench_play_search.py
Use --worlds 0 1 to compare the minimum budget with the same baseline.
Zero measures the ordinary closed-list policy. Physical search needs open
lists, so report its closed-list admission separately from those timings.
"""

import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
from dataclasses import replace
from math import ceil
from pathlib import Path
import resource
from statistics import median
from time import perf_counter

import managym
from managym.academy.deck_pools import NamedDeck, ensure_default_deck_pools
from managym.academy.opponent import default_opponent_id, policy_registry
from managym.academy.trace import GameConfig
from managym.academy.villain import HeuristicPolicy
from managym.bots import choose_bot
from managym.policy import PolicyRunner
from managym.search import SearchConfig, SearchDecision, SearchError


def available_mib() -> int:
    meminfo = Path("/proc/meminfo").read_text()
    return int(meminfo.split("MemAvailable:")[1].split()[0]) // 1024


def cpu_ticks() -> list[int]:
    # Linux /proc/stat, aggregate user through steal (guest is included in user).
    return [int(t) for t in Path("/proc/stat").read_text().splitlines()[0].split()[1:9]]


def game(decks: tuple[NamedDeck, ...], index: int) -> GameConfig:
    hero, bot = (decks[index * 2 + k].deck for k in range(2))
    return GameConfig(
        hero_deck=hero.main,
        villain_deck=bot.main,
        hero_sideboard=hero.sideboard,
        villain_sideboard=bot.sideboard,
        villain_type="policy",
        seed=609 + index,
        decklists="closed",
    )


def measure(config: GameConfig, runner: PolicyRunner) -> list[tuple[float, bool]]:
    env = managym.Env(seed=config.seed or 0, decision_memory=True)
    obs, _ = env.reset(config.to_rust())
    hero = HeuristicPolicy()
    rows = []
    for _ in range(300):
        if env.current_agent_index() == 1:
            start = perf_counter()
            try:
                decision = choose_bot(runner, env, obs)
            except SearchError as error:
                error.add_note(
                    f"seed={config.seed} decision={len(rows) + 1} "
                    f"elapsed={perf_counter() - start:.3f}s"
                )
                raise
            elapsed = perf_counter() - start
            action = decision.action
            branched = (
                isinstance(decision, SearchDecision)
                and decision.mirror is not None
                and decision.mirror.rollouts > 0
            )
            rows.append((elapsed, branched))
            if len(rows) == 24:
                break
        else:
            action = hero(env, obs)
        obs, _, done, truncated, _ = env.step(action)
        if done or truncated:
            break
    return rows


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--worlds", type=int, nargs="+", default=[0, 1, 2, 4])
    args = parser.parse_args()
    decks = next(p.decks for p in ensure_default_deck_pools() if p.id == "held-out")
    games = [game(decks, i) for i in range(2)]
    registry = policy_registry()
    key = default_opponent_id(registry).removeprefix("policy:")
    descriptor = registry.descriptor(key)
    print(descriptor.name, descriptor.artifacts, "seeds", [c.seed for c in games])
    if not (descriptor.recommended and descriptor.supports_search):
        raise ValueError("Expected a search-capable hosted default.")
    registry.load(key, games[0].to_rust(), seat=1, seed=0).close()
    with ThreadPoolExecutor(max_workers=2) as pool:
        for worlds in args.worlds:
            if available_mib() < 1400:
                raise MemoryError("Insufficient guest headroom")
            configs = games
            if worlds:
                spec = SearchConfig(worlds=worlds, depth=1)
                try:
                    replace(games[0], mirror=spec)
                except ValueError as error:
                    print("closed", worlds, error)
                else:
                    print("closed", worlds, "admitted")
                configs = [replace(c, decklists="open", mirror=spec) for c in games]
            with ExitStack() as stack:
                runners = []
                for config in configs:
                    runner = registry.load(
                        key,
                        config.to_rust(),
                        seat=1,
                        seed=config.seed or 0,
                        search=config.mirror,
                    )
                    stack.callback(runner.close)
                    runners.append(runner)
                before = cpu_ticks()
                rows = [
                    row
                    for group in pool.map(measure, configs, runners)
                    for row in group
                ]
            ticks = [a - b for a, b in zip(cpu_ticks(), before, strict=True)]
            ms = sorted(t * 1000 for t, _ in rows)
            print(
                f"{configs[0].decklists} worlds={worlds} n={len(ms)} "
                f"branched={sum(b for _, b in rows)} "
                f"ms p50={median(ms):.0f} p95={ms[ceil(len(ms) * 0.95) - 1]:.0f} max={max(ms):.0f} "
                f"peak_rss_mib={resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / 1024:.0f} "
                f"available_mib={available_mib()} steal={ticks[7] / sum(ticks):.1%}"
            )


if __name__ == "__main__":
    main()
