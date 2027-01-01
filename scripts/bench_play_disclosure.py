"""Compare hosted Neural vs the native heuristic on paired held-out TLA games.

Supply the actor safetensors and trophy corpus from the Play cache. Each deal
uses both Neural seat assignments, each with the same seed under both modes.
Only Neural inference is batched. Sampling matches the hosted checkpoint's
stochastic choice over all legal offers.
"""

import argparse
from collections.abc import Callable, Generator
from dataclasses import replace
from pathlib import Path
import random
from statistics import mean, stdev

import numpy as np

from manabot.backends.inference import load_evaluator
from manabot.infra.identity import file_sha256
from manabot.policy.rows import PolicyRows, PolicySpace
import managym
from managym.academy.deck_pools import _pools_from_corpus_file
from managym.disclosure import DecklistDisclosure
from managym.search import policy_probabilities


def play(
    setup: managym.GameSetup, seed: int, neural: int
) -> Generator[managym.Env, int, float]:
    env = managym.Env(seed=seed, decision_memory=True)
    obs, _ = env.reset(setup)
    heuristic = managym.Heuristic()
    for _ in range(2000):
        if env.current_agent_index() == neural:
            action = yield env
        else:
            action = heuristic.select_action(obs)
        obs, _, done, truncated, _ = env.step(action)
        if truncated:
            break
        if done:
            winner = env.winner_index()
            return 0.5 if winner is None else float(winner == neural)
    raise RuntimeError(f"Unfinished game: {seed=} {neural=} {setup.decklists=}")


def compare(
    decks: list[managym.PlayerConfig],
    space: PolicySpace,
    logits: Callable[[PolicyRows], np.ndarray],
) -> dict[tuple[int, int, DecklistDisclosure], float]:
    modes: tuple[DecklistDisclosure, ...] = ("closed", "open")
    games = {}
    for deal in range(len(decks) // 2):
        seed = 609 + deal
        players = decks[2 * deal : 2 * deal + 2]
        for seat in (0, 1):
            for mode in modes:
                setup = managym.GameSetup(players, decklists=mode)
                games[seed, seat, mode] = play(setup, seed, seat)

    # Refill finished lanes without coupling any game's random stream to
    # which other games are still in progress.
    waiting = iter(games)
    active = {}
    results = {}
    while len(results) < len(games):
        while len(active) < 16 and (key := next(waiting, None)) is not None:
            active[key] = (next(games[key]), random.Random(key[0]))
        rows = space.concatenate([space.encode(env) for env, _ in active.values()])
        priors = policy_probabilities(logits(rows), rows.action_counts)
        for key, prior in zip(list(active), priors, strict=True):
            _, rng = active[key]
            action = rng.choices(range(len(prior)), weights=prior.tolist(), k=1)[0]
            try:
                games[key].send(action)
            except StopIteration as end:
                results[key] = end.value
                del active[key]
                print(*key, end.value, flush=True)
    return results


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("actor", type=Path)
    parser.add_argument("corpus", type=Path)
    parser.add_argument("--deals", type=int, default=48)
    parser.add_argument("--device", choices=["cpu", "mlx", "cuda"], default="cpu")
    args = parser.parse_args()
    for path in (args.actor, args.corpus):
        print(path.name, file_sha256(path))
    (pool,) = _pools_from_corpus_file(args.corpus, only_splits=("held_out",))
    if pool.set_code != "TLA" or not 2 <= args.deals <= len(pool.decks) // 2:
        parser.error("Expected at least two distinct pairs of held-out TLA lists.")
    decks = [
        managym.PlayerConfig(item.name, item.deck.main, item.deck.sideboard)
        for item in random.Random(609).sample(pool.decks, 2 * args.deals)
    ]
    evaluator = load_evaluator(args.actor, device=args.device, precision="float32")
    print(evaluator.execution, flush=True)
    space = replace(evaluator.policy.observation_space, complete_offers=True)
    scores = compare(decks, space, lambda rows: evaluator(evaluator.prepare(rows)))
    for mode in ("closed", "open"):
        group = [s for (_, _, m), s in scores.items() if m == mode]
        print(
            mode,
            "W/L/D",
            group.count(1),
            group.count(0),
            group.count(0.5),
            f"{mean(group):.2%}",
        )
    deltas = [
        mean(
            scores[seed, seat, "open"] - scores[seed, seat, "closed"] for seat in (0, 1)
        )
        for seed in range(609, 609 + args.deals)
    ]
    print(
        f"Open minus closed {mean(deltas):+.2%}, paired SE {stdev(deltas) / len(deltas) ** 0.5:.2%}"
    )


if __name__ == "__main__":
    main()
